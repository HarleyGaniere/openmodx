//! The lanes, under the Librarian: a transport, a bar ruler, and a lane
//! for each part of the arrangement with its takes placed on it.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use nih_plug_egui::egui::{self, Color32, Pos2, Rect, RichText, Sense, Stroke, Ui};

use crate::lanes::{self, Lanes, Status};
use crate::library::short;
use crate::midi_editor::CcLane;
use crate::modx::{Command, State};
use crate::song::Song;
use crate::takes::{Arrangement, BlockId, TakeId};
use crate::theme::{Palette, NEUTRAL};

const HEAD: f32 = 210.0;
/// How near a block's edge the pointer trims it, in points.
const EDGE: f32 = 6.0;
const LANE: f32 = 54.0;
const RULER: f32 = 22.0;
const REC: Color32 = Color32::from_rgb(218, 68, 83);

/// Colours for lanes: Plasma's accent colours, gray left out.
const COLORS: [Color32; 9] = [
    Color32::from_rgb(0x3D, 0xAE, 0xE9),
    Color32::from_rgb(0x3D, 0xD4, 0x25),
    Color32::from_rgb(0xE9, 0x64, 0x3A),
    Color32::from_rgb(0xB8, 0x75, 0xDC),
    Color32::from_rgb(0xE8, 0xCB, 0x2D),
    Color32::from_rgb(0x00, 0xD3, 0xB8),
    Color32::from_rgb(0xE9, 0x3A, 0x9A),
    Color32::from_rgb(0x92, 0x6E, 0xE4),
    Color32::from_rgb(0xE9, 0x3D, 0x58),
];

/// A lane's colour: the one chosen for it, or the next usual one.
fn lane_color(lanes: &[crate::takes::Lane], i: usize) -> Color32 {
    match lanes.get(i).and_then(|l| l.color) {
        Some(c) => crate::theme::rgb(c),
        None => COLORS[i % COLORS.len()],
    }
}

/// A take being dragged from the Librarian's list.
#[derive(Clone, Debug, PartialEq)]
pub struct DragTake {
    pub path: std::path::PathBuf,
    /// The project's take, when it's one; a library file otherwise.
    pub take: Option<TakeId>,
    pub midi: bool,
}

/// The controllers a take moves, the busiest first, each with its moves.
fn controllers(events: &[(f64, Vec<u8>)]) -> Vec<(CcLane, Vec<(f64, f32)>)> {
    let mut out: Vec<(CcLane, Vec<(f64, f32)>)> = Vec::new();
    for (t, e) in events {
        let lane = match (e.first().map(|s| s & 0xF0), e.len()) {
            (Some(0xB0), 3) => CcLane::Cc(e[1]),
            (Some(0xE0), 3) => CcLane::PitchBend,
            (Some(0xD0), 2) => CcLane::Pressure,
            _ => continue,
        };
        let Some((v, _)) = lane.value(e) else {
            continue;
        };
        let v = v as f32 / lane.max() as f32;
        match out.iter_mut().find(|(l, _)| *l == lane) {
            Some((_, m)) => m.push((*t, v)),
            None => out.push((lane, vec![(*t, v)])),
        }
    }
    // Controllers that never move (a bank select, a volume set once) are
    // left out; the rest go busiest first.
    out.retain(|(_, m)| m.len() > 1);
    out.sort_by_key(|(_, m)| std::cmp::Reverse(m.len()));
    out
}

/// An audio take's loudness to draw, and its length in seconds.
type Peaks = (Arc<Vec<f32>>, f64);

/// A take's notes in beats, to draw in its blocks: start, length, key.
type Notes = Arc<Vec<(f64, f64, u8)>>;

/// A take's controller moves, to draw in its blocks: which controller, and
/// its moves in beats with values from 0 to 1. Velocity is never one.
type Ccs = Arc<Vec<(CcLane, Vec<(f64, f32)>)>>;

/// The controllers drawn on a block, at most.
const CCS_SHOWN: usize = 3;

pub struct LanesView {
    lanes: Arc<Lanes>,
    /// The block picked.
    pub picked: Option<BlockId>,
    /// The lane picked, where takes go.
    pub lane: usize,
    /// A block being dragged: which, and how far from its start it was
    /// caught, in beats.
    drag: Option<(BlockId, f64)>,
    /// A block's edge being dragged: its left edge when true.
    trim: Option<(BlockId, bool)>,
    /// A take's notes being edited.
    editor: Option<crate::midi_editor::MidiEditor>,
    notes: HashMap<PathBuf, Option<Notes>>,
    ccs: HashMap<PathBuf, Option<Ccs>>,
    /// A take let go over a lane: which, the lane and the beat.
    dropped: Option<(Arc<DragTake>, usize, f64)>,
    /// Blocks picked as well, with Shift or Ctrl.
    more: Vec<BlockId>,
    /// Audio takes' loudness for drawing, and their seconds.
    peaks: HashMap<PathBuf, Option<Peaks>>,
    /// A block's notes being rendered, to stack the audio in it.
    pending: Option<Pending>,
}

/// A render whose audio goes into a block as another take.
struct Pending {
    block: BlockId,
    dir: PathBuf,
    name: String,
    since: std::time::SystemTime,
    tempo: f64,
    lead: f64,
    performance: String,
    running: bool,
}

impl LanesView {
    /// Opens the MIDI editor on a block, as double-clicking it does.
    pub fn edit_notes(&mut self, block: BlockId) {
        let arr = self.lanes.arrangement();
        let take = arr
            .blocks
            .iter()
            .find(|b| b.id == block)
            .and_then(|b| arr.take(b.take).cloned());
        if let Some(take) = take {
            match crate::midi_editor::MidiEditor::open(block, &take) {
                Ok(ed) => self.editor = Some(ed),
                Err(e) => self.lanes.say(Some(e)),
            }
        }
    }

    /// The first block on the lanes, if any.
    pub fn first_block(&self) -> Option<BlockId> {
        self.lanes.arrangement().blocks.first().map(|b| b.id)
    }

    pub fn new(lanes: Arc<Lanes>) -> Self {
        LanesView {
            lanes,
            picked: None,
            lane: 0,
            drag: None,
            trim: None,
            editor: None,
            notes: HashMap::new(),
            ccs: HashMap::new(),
            dropped: None,
            more: Vec::new(),
            peaks: HashMap::new(),
            pending: None,
        }
    }

    pub fn lanes(&self) -> &Arc<Lanes> {
        &self.lanes
    }

    /// Places `take` on the picked lane: at the play position, or after
    /// what's on the lane when that's further on.
    pub fn place(&mut self, take: TakeId) {
        let pos = self.lanes.status().pos;
        let lane = self.lane;
        let id = self.lanes.edit(|a| {
            if a.lanes.is_empty() {
                a.add_lane();
            }
            let lane = lane.min(a.lanes.len() - 1);
            let at = if a.snap { pos.floor() } else { pos };
            a.place(take, lane, at)
        });
        self.picked = Some(id);
    }

    fn ccs(&mut self, path: &std::path::Path) -> Option<Ccs> {
        self.ccs
            .entry(path.to_path_buf())
            .or_insert_with(|| {
                let events = crate::takes::events(path).ok()?;
                Some(Arc::new(controllers(&events)))
            })
            .clone()
    }

    fn notes(&mut self, path: &std::path::Path) -> Option<Notes> {
        self.notes
            .entry(path.to_path_buf())
            .or_insert_with(|| {
                let song = Song::load(path).ok()?;
                let b = song.bpm / 60.0;
                Some(Arc::new(
                    song.tracks
                        .iter()
                        .flat_map(|t| t.notes.iter())
                        .map(|n| (n.start * b, n.length * b, n.key))
                        .collect(),
                ))
            })
            .clone()
    }

    fn peaks(&mut self, path: &std::path::Path) -> Option<Peaks> {
        self.peaks
            .entry(path.to_path_buf())
            .or_insert_with(|| {
                crate::render::read_take(path)
                    .ok()
                    .map(|t| (Arc::new(t.peaks), t.seconds))
            })
            .clone()
    }

    /// Renders a block's notes through the MODX, to stack the audio in it
    /// as another take once it's done.
    fn render_take(
        &mut self,
        arr: &mut Arrangement,
        id: BlockId,
        state: &State,
        tempo: f64,
        send: &mut dyn FnMut(Command),
    ) {
        let Some(b) = arr.blocks.iter().find(|b| b.id == id).cloned() else {
            return;
        };
        let Some(take) = arr.take(b.take).cloned().filter(|t| !t.audio) else {
            return;
        };
        // The whole take from its start, so the audio lines up with it
        // however the block is trimmed.
        let mut one = arr.clone();
        one.blocks = vec![crate::takes::Block {
            start: 0.0,
            offset: 0.0,
            length: None,
            alts: Vec::new(),
            ..b.clone()
        }];
        for l in &mut one.lanes {
            l.mute = false;
        }
        let name = format!("{} (MODX audio)", take.name);
        let mut song = lanes::song(&one, tempo);
        song.name = name.clone();
        let dir = arr.audio_dir(&state.folders);
        self.pending = Some(Pending {
            block: id,
            dir: dir.clone(),
            name,
            since: std::time::SystemTime::now(),
            tempo,
            lead: arr.delay_ms.max(0.0) / 1000.0,
            performance: take.performance.clone(),
            running: false,
        });
        send(Command::Render {
            song: Arc::new(song),
            dir: Some(dir),
        });
    }

    /// Stacks a finished render in its block.
    fn finish_render(&mut self, arr: &mut Arrangement, state: &State) {
        let Some(p) = &mut self.pending else { return };
        if state.render.done.is_some() {
            p.running = true;
            return;
        }
        if !p.running {
            if p.since.elapsed().is_ok_and(|e| e.as_secs() > 15) {
                self.pending = None;
            }
            return;
        }
        let found = std::fs::read_dir(&p.dir).ok().and_then(|d| {
            d.flatten()
                .filter(|e| e.path().extension().is_some_and(|x| x == "wav"))
                .filter(|e| {
                    e.path()
                        .file_stem()
                        .is_some_and(|s| s.to_string_lossy().starts_with(&p.name))
                })
                .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
                .filter(|(m, _)| *m >= p.since)
                .max_by_key(|(m, _)| *m)
                .map(|(_, path)| path)
        });
        let p = self.pending.take().unwrap();
        let Some(path) = found else {
            // Cancelled, or it failed: the render's own message says why.
            return;
        };
        match lanes::import_audio(arr, &path, p.tempo) {
            Ok(id) => {
                if let Some(t) = arr.takes.iter_mut().find(|t| t.id == id) {
                    t.lead = p.lead;
                    t.performance = p.performance.clone();
                }
                arr.stack(p.block, id);
                self.lanes.say(Some(format!(
                    "\"{}\" is stacked in its block and plays now; T switches back to the notes.",
                    p.name
                )));
            }
            Err(e) => self.lanes.say(Some(e)),
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, state: &State, send: &mut dyn FnMut(Command), pal: &Palette) {
        let st = self.lanes.status();
        if self.lanes.arrangement().project.trim().is_empty() {
            // Named once, so where its takes go doesn't change by the minute.
            self.lanes.edit(|a| {
                a.project_name();
            });
        }
        let mut arr = self.lanes.arrangement();
        let before = arr.clone();
        // A take written since: read its notes afresh.
        self.notes
            .retain(|p, n| n.is_some() || !arr.takes.iter().any(|t| &t.file == p));
        self.ccs
            .retain(|p, n| n.is_some() || !arr.takes.iter().any(|t| &t.file == p));

        if let Some(p) = &state.performance {
            self.lanes.set_performance(p.name.trim_end());
        }
        egui::TopBottomPanel::bottom("lanes-transport")
            .frame(
                egui::Frame::NONE
                    .fill(pal.header)
                    .inner_margin(egui::Margin::symmetric(8, 6)),
            )
            .show_inside(ui, |ui| self.transport(ui, &st, &mut arr, state, send, pal));
        ui.horizontal(|ui| {
            ui.label(RichText::new("LANES").small().strong().color(pal.dim));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("+ Lane").clicked() {
                    self.lane = arr.add_lane();
                }
            });
        });
        let (bar, sig) = if st.host || !arr.follow_host {
            (crate::takes::bar_beats(st.sig), st.sig)
        } else {
            (arr.bar_beats(), arr.sig)
        };
        let _ = sig;
        // Show at least 8 bars, and room past the end.
        let span = (arr.length().max(st.pos) + 2.0 * bar).max(8.0 * bar);
        let span = (span / bar).ceil() * bar;

        let width = ui.available_width();
        let (ruler, r) = ui.allocate_exact_size(egui::vec2(width, RULER), Sense::click_and_drag());
        let track = Rect::from_min_max(Pos2::new(ruler.left() + HEAD, ruler.top()), ruler.max);
        let x_of = |beat: f64| track.left() + (beat / span) as f32 * track.width();
        let beat_of = |x: f32| ((x - track.left()) / track.width()) as f64 * span;
        self.ruler(ui, track, span, bar, &arr, pal);
        if let Some(p) = r.interact_pointer_pos().filter(|p| p.x >= track.left()) {
            if r.clicked() || r.dragged() {
                let b = beat_of(p.x).max(0.0);
                self.lanes.locate(if arr.snap { b.round() } else { b });
            }
        }

        let height = ui.available_height().max(LANE);
        let mut remove = None;
        egui::ScrollArea::vertical()
            .id_salt("lanes")
            .auto_shrink([false, false])
            .max_height(height)
            .show(ui, |ui| {
                for i in 0..arr.lanes.len() {
                    let (row, _) = ui.allocate_exact_size(egui::vec2(width, LANE), Sense::hover());
                    let head = Rect::from_min_size(row.min, egui::vec2(HEAD - 6.0, LANE - 4.0));
                    let body = Rect::from_min_max(
                        Pos2::new(row.left() + HEAD, row.top()),
                        Pos2::new(row.right(), row.bottom() - 4.0),
                    );
                    if self.lane_head(ui, head, i, &mut arr, pal) {
                        remove = Some(i);
                    }
                    self.lane_body(ui, body, i, &mut arr, span, &st, pal);
                }
                // The play position across every lane.
                let top = ui.min_rect().top();
                let bottom = ui.min_rect().bottom();
                let x = x_of(st.pos);
                if x >= track.left() && x <= track.right() {
                    let color = if st.recording.is_some() {
                        REC
                    } else {
                        pal.playhead
                    };
                    ui.painter().line_segment(
                        [Pos2::new(x, top), Pos2::new(x, bottom)],
                        Stroke::new(1.5_f32, color),
                    );
                }
            });
        if let Some(i) = remove {
            arr.remove_lane(i);
            self.lane = self.lane.min(arr.lanes.len().saturating_sub(1));
        }
        let ruler_x = x_of(st.pos);
        if ruler_x >= track.left() && ruler_x <= track.right() {
            ui.painter().line_segment(
                [
                    Pos2::new(ruler_x, track.top()),
                    Pos2::new(ruler_x, track.bottom()),
                ],
                Stroke::new(1.5_f32, pal.playhead),
            );
        }

        self.finish_render(&mut arr, state);
        // A take let go over a lane goes there: MIDI takes play on the MODX,
        // audio takes from the plugin's output.
        if let Some((drag, lane, beat)) = self.dropped.take() {
            {
                let id = match drag.take {
                    Some(id) => Ok(id),
                    None if drag.midi => crate::lanes::import(&mut arr, &state.folders, &drag.path),
                    None => crate::lanes::import_audio(&mut arr, &drag.path, st.tempo),
                };
                match id {
                    Ok(id) => {
                        let at = if arr.snap { beat.round() } else { beat };
                        self.picked = Some(arr.place(id, lane, at.max(0.0)));
                        self.lane = lane;
                    }
                    Err(e) => self.lanes.say(Some(e)),
                }
            }
        }

        if let Some(ed) = &mut self.editor {
            use crate::midi_editor::Done;
            let head = arr
                .blocks
                .iter()
                .find(|b| b.id == ed.block)
                .map(|b| st.pos - b.start + b.offset);
            match ed.ui(ui.ctx(), &mut arr, &state.folders, pal, head, st.playing) {
                Done::Open => {}
                Done::Closed => self.editor = None,
                Done::Saved(m) => self.lanes.say(Some(m)),
            }
        }
        // Home and End go to the start and the end; Space plays and stops.
        if !ui.ctx().wants_keyboard_input() {
            let (home, end, space) = ui.input(|i| {
                (
                    i.key_pressed(egui::Key::Home),
                    i.key_pressed(egui::Key::End),
                    i.key_pressed(egui::Key::Space),
                )
            });
            if home {
                self.lanes.locate(0.0);
            }
            if end {
                self.lanes.locate(arr.length());
            }
            if space {
                if st.playing && !st.host {
                    self.lanes.stop();
                } else if !st.playing {
                    self.lanes.play();
                }
            }
        }
        // S splits the picked block at the playhead.
        // The MIDI editor has the keys while it's open.
        let keys = self.editor.is_none() && !ui.ctx().wants_keyboard_input();
        if ui.input(|i| i.key_pressed(egui::Key::S)) && keys {
            if let Some(id) = self.picked {
                if let Some(new) = arr.split(id, st.pos) {
                    self.picked = Some(new);
                }
            }
        }
        // T plays the picked blocks' next take, as REAPER's T.
        if ui.input(|i| i.key_pressed(egui::Key::T)) && keys {
            for id in self.picked.iter().chain(self.more.iter()) {
                arr.next_take(*id);
            }
        }
        // Delete takes the picked block off its lane.
        if ui.input(|i| i.key_pressed(egui::Key::Delete)) && keys {
            if let Some(id) = self.picked.take() {
                arr.blocks.retain(|b| b.id != id);
            }
        }
        if arr != before {
            self.lanes.edit(|a| *a = arr);
        }
        if st.playing {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(30));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn transport(
        &mut self,
        ui: &mut Ui,
        st: &Status,
        arr: &mut Arrangement,
        state: &State,
        send: &mut dyn FnMut(Command),
        pal: &Palette,
    ) {
        let line = if let Some(f) = state.render.done {
            Some((format!("Rendering… {:.0}%", f * 100.0), pal.dim))
        } else if st.recording.is_some() {
            Some(("Recording what's played on the MODX.".to_string(), REC))
        } else if st.armed {
            Some((
                "Ready to record: press Play here or in the DAW.".to_string(),
                REC,
            ))
        } else if let Some(m) = &st.message {
            Some((m.clone(), pal.dim))
        } else {
            state.render.message.clone().map(|m| (m, pal.dim))
        };
        if let Some((text, color)) = line {
            ui.label(RichText::new(text).color(color));
        }
        ui.horizontal(|ui| {
            if icon(ui, Icon::Start, false, pal)
                .on_hover_text("Go to the start (Home)")
                .clicked()
            {
                self.lanes.locate(0.0);
            }
            if icon(ui, Icon::End, false, pal)
                .on_hover_text("Go to the end of the last block (End)")
                .clicked()
            {
                self.lanes.locate(arr.length());
            }
            if icon(ui, Icon::Play, st.playing, pal)
                .on_hover_text(if arr.follow_host {
                    "Play (the DAW's Play plays the lanes too)"
                } else {
                    "Play"
                })
                .clicked()
            {
                self.lanes.play();
            }
            if icon(ui, Icon::Pause, self.lanes.paused() && !st.playing, pal)
                .on_hover_text("Pause where it is; Pause or Play again goes on from there")
                .clicked()
            {
                self.lanes.pause();
            }
            if icon(ui, Icon::Stop, false, pal)
                .on_hover_text("Stop, back to where Play was pressed (Space); again goes to the start")
                .clicked()
            {
                self.lanes.stop();
            }
            if icon(ui, Icon::Rec, st.armed, pal)
                .on_hover_text("Record what's played on the MODX onto the armed lanes, while playing")
                .clicked()
            {
                self.lanes.arm(!st.armed);
            }
            ui.separator();
            ui.toggle_value(&mut arr.looping, "Loop");
            if arr.looping {
                let bar = arr.bar_beats();
                let mut from = (arr.loop_range.0 / bar).round() as u32 + 1;
                let mut to = (arr.loop_range.1 / bar).round() as u32;
                ui.add(egui::DragValue::new(&mut from).range(1..=999).prefix("bars "));
                ui.add(egui::DragValue::new(&mut to).range(from..=999).prefix("to "));
                arr.loop_range = ((from - 1) as f64 * bar, to.max(from) as f64 * bar);
            }
            ui.toggle_value(&mut arr.snap, "Snap beat");
            ui.toggle_value(&mut arr.follow_host, "Follow the DAW")
                .on_hover_text("Play along with the DAW's transport, at its tempo");
            ui.separator();
            let rendering = state.render.done.is_some();
            let can = !arr.blocks.is_empty() && state.port.is_some() && !rendering;
            let dir = arr.audio_dir(&state.folders);
            if ui
                .add_enabled(can, egui::Button::new("Render"))
                .on_hover_text(format!(
                    "Play the lanes into the MODX and record what it sounds like, as an audio take in {}",
                    short(&dir)
                ))
                .clicked()
            {
                send(Command::Render {
                    song: Arc::new(lanes::song(arr, st.tempo)),
                    dir: Some(dir),
                });
            }
            if rendering && ui.button("Cancel").clicked() {
                send(Command::CancelRender);
            }
            ui.label(RichText::new("MODX delay").color(pal.dim))
                .on_hover_text(
                    "How much later the MODX is heard than the DAW's own audio: the lanes \
                     play that much early to make up for it",
                );
            ui.add(
                egui::DragValue::new(&mut arr.delay_ms)
                    .range(0.0..=500.0)
                    .speed(0.5)
                    .suffix(" ms"),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let pos = st.pos.max(0.0);
                let bar = crate::takes::bar_beats(st.sig);
                ui.label(
                    RichText::new(format!(
                        "{}.{}",
                        (pos / bar).floor() as u64 + 1,
                        ((pos % bar).floor() as u64) + 1
                    ))
                    .monospace()
                    .color(pal.accent),
                );
                ui.label(RichText::new("Bar").small().color(pal.dim));
                if st.host || (arr.follow_host && st.tempo != arr.bpm) {
                    ui.label(RichText::new(format!("{:.1}", st.tempo)).monospace().color(pal.accent));
                    ui.label(RichText::new("BPM").small().color(pal.dim));
                    ui.label(
                        RichText::new(format!("{}/{}", st.sig.0, st.sig.1))
                            .monospace()
                            .color(pal.accent),
                    );
                } else {
                    ui.add(
                        egui::DragValue::new(&mut arr.bpm)
                            .range(20.0..=300.0)
                            .speed(0.2)
                            .max_decimals(1),
                    );
                    ui.label(RichText::new("BPM").small().color(pal.dim));
                    egui::ComboBox::from_id_salt("sig-den")
                        .width(36.0)
                        .selected_text(arr.sig.1.to_string())
                        .show_ui(ui, |ui| {
                            for d in [2u32, 4, 8, 16] {
                                ui.selectable_value(&mut arr.sig.1, d, d.to_string());
                            }
                        });
                    ui.label("/");
                    ui.add(egui::DragValue::new(&mut arr.sig.0).range(1..=16));
                }
                ui.label(RichText::new("Sig").small().color(pal.dim));
                ui.add_space(8.0);
                let what = if st.recording.is_some() {
                    "Recording"
                } else if st.playing && st.host {
                    "Playing with the DAW"
                } else if st.playing {
                    "Playing"
                } else {
                    "Stopped"
                };
                ui.label(RichText::new(what).color(pal.dim));
            });
        });
        // What can be done with the picked block, on a row of its own.
        if self.picked.is_some() {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Picked").color(pal.dim));
                if let Some(id) = self.picked {
                    let inside = arr
                        .blocks
                        .iter()
                        .find(|b| b.id == id)
                        .is_some_and(|b| st.pos > b.start && st.pos < arr.end(b));
                    if ui
                        .add_enabled(inside, egui::Button::new("Split"))
                        .on_hover_text("Split the picked take at the playhead (S)")
                        .on_disabled_hover_text("Put the playhead inside the picked take to split it")
                        .clicked()
                    {
                        if let Some(new) = arr.split(id, st.pos) {
                            self.picked = Some(new);
                        }
                    }
                    if ui.button("Delete").on_hover_text("Take the picked take off its lane").clicked() {
                        arr.blocks.retain(|b| b.id != id);
                        self.picked = None;
                    }
                    let b = arr.blocks.iter().find(|b| b.id == id).cloned();
                    let midi = b
                        .as_ref()
                        .and_then(|b| arr.take(b.take))
                        .is_some_and(|t| !t.audio);
                    let can = midi && state.port.is_some() && state.render.done.is_none();
                    if ui
                        .add_enabled(can, egui::Button::new("Render to a take"))
                        .on_hover_text(
                            "Plays the picked take's notes into the MODX and stacks what it \
                             sounds like in the same block, as REAPER's \"Apply track FX as new \
                             take\": T switches between the notes and the audio",
                        )
                        .clicked()
                    {
                        self.render_take(arr, id, state, st.tempo, send);
                    }
                    if let Some(b) = b.filter(|b| !b.alts.is_empty()) {
                        let order = b.sorted_takes();
                        let n = order.iter().position(|&t| t == b.take).unwrap_or(0) + 1;
                        if ui
                            .button(format!("Next take ({n}/{})", order.len()))
                            .on_hover_text("Play the block's next take (T)")
                            .clicked()
                        {
                            arr.next_take(id);
                        }
                        if ui
                            .button("Explode")
                            .on_hover_text("Each take back in a block of its own, on the lanes below")
                            .clicked()
                        {
                            arr.explode(id);
                        }
                    }
                    if !self.more.is_empty() {
                        let mut ids = vec![id];
                        ids.extend(self.more.iter().copied().filter(|m| *m != id));
                        if ui
                            .button(format!("Implode {} into takes", ids.len()))
                            .on_hover_text(
                                "As REAPER's \"Implode items across tracks into takes\": the \
                                 picked blocks become one, on the topmost lane, with a take for each",
                            )
                            .clicked()
                        {
                            if let Some(k) = arr.implode(&ids) {
                                self.picked = Some(k);
                                self.more.clear();
                            }
                        }
                    }
                }
            });
        }
    }

    fn ruler(&self, ui: &Ui, track: Rect, span: f64, bar: f64, arr: &Arrangement, pal: &Palette) {
        let p = ui.painter();
        p.rect_filled(track, 2.0, pal.window);
        if arr.looping {
            let x0 = track.left() + (arr.loop_range.0 / span) as f32 * track.width();
            let x1 = track.left() + (arr.loop_range.1 / span) as f32 * track.width();
            let r = Rect::from_min_max(
                Pos2::new(x0, track.top()),
                Pos2::new(x1.min(track.right()), track.bottom()),
            );
            p.rect_filled(r, 2.0, pal.accent.gamma_multiply(0.35));
        }
        let bars = (span / bar).round() as u32;
        let every = (bars / 24).max(1);
        for n in 0..bars {
            let x = track.left() + ((n as f64 * bar) / span) as f32 * track.width();
            p.line_segment(
                [
                    Pos2::new(x, track.bottom() - 6.0),
                    Pos2::new(x, track.bottom()),
                ],
                Stroke::new(1.0_f32, pal.line),
            );
            if n % every == 0 {
                p.text(
                    Pos2::new(x + 3.0, track.center().y),
                    egui::Align2::LEFT_CENTER,
                    format!("{}", n + 1),
                    egui::FontId::proportional(11.0),
                    pal.dim,
                );
            }
        }
    }

    /// The lane's header; true when its remove button was pressed.
    fn lane_head(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        i: usize,
        arr: &mut Arrangement,
        pal: &Palette,
    ) -> bool {
        let picked = self.lane == i;
        let fill = if picked { pal.hover } else { pal.window };
        ui.painter().rect_filled(rect, 3.0, fill);
        let color = lane_color(&arr.lanes, i);
        ui.painter().rect_filled(
            Rect::from_min_size(rect.min, egui::vec2(4.0, rect.height())),
            1.0,
            color,
        );
        let r = ui.interact(rect, ui.id().with(("lane-head", i)), Sense::click());
        if r.clicked() {
            self.lane = i;
        }
        let mut removed = false;
        let inner = rect.shrink2(egui::vec2(8.0, 4.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(
            Pos2::new(inner.left() + 4.0, inner.top()),
            inner.max,
        )));
        let lane = &mut arr.lanes[i];
        child.horizontal(|ui| {
            let [r, g, b, _] = color.to_array();
            let mut rgb = [r, g, b];
            if egui::color_picker::color_edit_button_srgb(ui, &mut rgb)
                .on_hover_text("The lane's colour")
                .changed()
            {
                lane.color = Some(rgb);
            }
            ui.add(
                egui::TextEdit::singleline(&mut lane.name)
                    .desired_width(92.0)
                    .frame(false),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(egui::Button::new(RichText::new("×").color(pal.dim)).frame(false))
                    .on_hover_text("Remove the lane and what's on it")
                    .clicked()
                {
                    removed = true;
                }
            });
        });
        child.horizontal(|ui| {
            toggle(ui, "M", &mut lane.mute, NEUTRAL, pal).on_hover_text("Mute");
            toggle(ui, "R", &mut lane.rec, REC, pal)
                .on_hover_text("Arm: recordings go on this lane");
            let text = match lane.channel {
                None => "Ch: as played".to_string(),
                Some(c) => format!("Ch {}", c + 1),
            };
            egui::ComboBox::from_id_salt(("lane-ch", i))
                .width(92.0)
                .selected_text(text)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut lane.channel, None, "As played")
                        .on_hover_text(
                            "Each take plays on its own channels, and every channel is recorded",
                        );
                    for c in 0..16u8 {
                        ui.selectable_value(
                            &mut lane.channel,
                            Some(c),
                            format!("Channel {}", c + 1),
                        );
                    }
                })
                .response
                .on_hover_text("The MODX Part's channel this lane plays and records");
        });
        removed
    }

    #[allow(clippy::too_many_arguments)]
    fn lane_body(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        i: usize,
        arr: &mut Arrangement,
        span: f64,
        st: &Status,
        pal: &Palette,
    ) {
        let p = ui.painter().clone();
        p.rect_filled(rect, 3.0, pal.view);
        p.rect_stroke(
            rect,
            3.0,
            Stroke::new(1.0_f32, pal.line),
            egui::StrokeKind::Inside,
        );
        let x_of = |beat: f64| rect.left() + (beat / span) as f32 * rect.width();
        let beat_of = |x: f32| ((x - rect.left()) / rect.width()) as f64 * span;
        let bg = ui.interact(rect, ui.id().with(("lane-body", i)), Sense::click());
        if bg.clicked() {
            self.lane = i;
            self.picked = None;
        }
        if let (Some(_), Some(p)) = (
            bg.dnd_hover_payload::<DragTake>(),
            ui.ctx().pointer_hover_pos(),
        ) {
            let x = p.x;
            p_line(ui, rect, x, pal);
        }
        if let (Some(d), Some(p)) = (
            bg.dnd_release_payload::<DragTake>(),
            ui.ctx().pointer_interact_pos(),
        ) {
            self.dropped = Some((d, i, beat_of(p.x).max(0.0)));
        }
        // Recording in progress on an armed lane.
        if let Some(from) = st.recording.filter(|_| arr.lanes[i].rec) {
            let r = Rect::from_min_max(
                Pos2::new(x_of(from), rect.top() + 2.0),
                Pos2::new(x_of(st.pos).max(x_of(from) + 2.0), rect.bottom() - 2.0),
            );
            p.rect_filled(r, 3.0, REC.gamma_multiply(0.35));
        }
        let color = lane_color(&arr.lanes, i);
        let ids: Vec<BlockId> = arr
            .blocks
            .iter()
            .filter(|b| b.lane == i)
            .map(|b| b.id)
            .collect();
        for id in ids {
            let Some(b) = arr.blocks.iter().find(|b| b.id == id).cloned() else {
                continue;
            };
            let Some(take) = arr.take(b.take).cloned() else {
                continue;
            };
            let r = Rect::from_min_max(
                Pos2::new(x_of(b.start), rect.top() + 3.0),
                Pos2::new(
                    x_of(arr.end(&b)).max(x_of(b.start) + 6.0),
                    rect.bottom() - 3.0,
                ),
            );
            let picked = self.picked == Some(id) || self.more.contains(&id);
            let muted = arr.lanes[i].mute;
            let color = match pal.own {
                Some(c) if take.audio => c,
                _ => color,
            };
            let fill = color.gamma_multiply(if muted { 0.25 } else { 0.55 });
            p.rect_filled(r, 3.0, fill);
            if picked {
                p.rect_stroke(
                    r,
                    3.0,
                    Stroke::new(2.0_f32, pal.text),
                    egui::StrokeKind::Inside,
                );
            }
            // Its notes, scaled to the block's height.
            if let Some(notes) = self.notes(&take.file) {
                let (lo, hi) = notes
                    .iter()
                    .fold((127u8, 0u8), |(lo, hi), n| (lo.min(n.2), hi.max(n.2)));
                let range = (hi.saturating_sub(lo)).max(12) as f32;
                let inner = r.shrink2(egui::vec2(2.0, 14.0));
                let (from, to) = (b.offset, b.offset + arr.len(&b));
                for &(s, l, k) in notes.iter() {
                    let s = s.min(take.beats);
                    if s + l <= from || s >= to {
                        continue;
                    }
                    let x0 = x_of(b.start + s.max(from) - from);
                    let x1 = x_of(b.start + (s + l).min(to) - from).max(x0 + 1.5);
                    let y = inner.bottom() - (k.saturating_sub(lo)) as f32 / range * inner.height();
                    p.line_segment(
                        [Pos2::new(x0, y), Pos2::new(x1.min(r.right()), y)],
                        Stroke::new(2.0_f32, pal.text.gamma_multiply(0.8)),
                    );
                }
            }
            // Its controller moves (mod wheel, expression, sustain, bend),
            // as steps along the bottom.
            let ccs = if take.audio {
                None
            } else {
                self.ccs(&take.file)
            };
            if let Some(ccs) = ccs.as_ref().filter(|c| !c.is_empty()) {
                let band = Rect::from_min_max(
                    Pos2::new(r.left() + 1.0, r.bottom() - (r.height() - 16.0) * 0.45),
                    r.right_bottom() - egui::vec2(1.0, 2.0),
                );
                let (from, to) = (b.offset, b.offset + arr.len(&b));
                for (k, (_, moves)) in ccs.iter().take(CCS_SHOWN).enumerate() {
                    // Amber, Plasma's yellow: seen on every lane colour.
                    let c = egui::Color32::from_rgb(0xFD, 0xBC, 0x4B)
                        .gamma_multiply(1.0 - k as f32 * 0.3);
                    let y_of = |v: f32| band.bottom() - v * band.height();
                    let x_at = |t: f64| x_of(b.start + t.clamp(from, to) - from);
                    // The value the block starts on, then each move inside it.
                    let mut last = moves
                        .iter()
                        .take_while(|(t, _)| *t <= from)
                        .last()
                        .map(|m| (x_at(from), y_of(m.1)));
                    for &(t, v) in moves.iter().filter(|(t, _)| *t > from && *t < to) {
                        let (x, y) = (x_at(t), y_of(v));
                        if let Some((lx, ly)) = last {
                            p.line_segment(
                                [Pos2::new(lx, ly), Pos2::new(x, ly)],
                                Stroke::new(1.5_f32, c),
                            );
                            p.line_segment(
                                [Pos2::new(x, ly), Pos2::new(x, y)],
                                Stroke::new(1.5_f32, c),
                            );
                        }
                        last = Some((x, y));
                    }
                    if let Some((lx, ly)) = last {
                        p.line_segment(
                            [Pos2::new(lx, ly), Pos2::new(x_at(to), ly)],
                            Stroke::new(1.5_f32, c),
                        );
                    }
                }
            }
            // An audio take's sound.
            if take.audio {
                if let Some((peaks, secs)) = self.peaks(&take.file) {
                    let inner = Rect::from_min_max(
                        Pos2::new(r.left() + 1.0, r.top() + 15.0),
                        r.right_bottom() - egui::vec2(1.0, 2.0),
                    );
                    let mid = inner.center().y;
                    let clip = ui.clip_rect();
                    let mut x = inner.left().max(clip.left());
                    while x < inner.right().min(clip.right()) {
                        let sec = (beat_of(x) - b.start + b.offset) * 60.0 / take.bpm.max(1.0)
                            + take.lead;
                        let k = (sec / secs.max(1e-6) * peaks.len() as f64) as isize;
                        if k >= 0 && (k as usize) < peaks.len() {
                            let h = peaks[k as usize].min(1.0) * inner.height() / 2.0;
                            p.line_segment(
                                [Pos2::new(x, mid - h), Pos2::new(x, mid + h)],
                                Stroke::new(1.0_f32, pal.text.gamma_multiply(0.75)),
                            );
                        }
                        x += 1.5;
                    }
                }
            }
            let label = if b.alts.is_empty() {
                take.name.clone()
            } else {
                let order = b.sorted_takes();
                let n = order.iter().position(|&t| t == b.take).unwrap_or(0) + 1;
                format!("Take {n}/{}: {}", order.len(), take.name)
            };
            p.text(
                r.left_top() + egui::vec2(4.0, 2.0),
                egui::Align2::LEFT_TOP,
                label,
                egui::FontId::proportional(11.0),
                pal.text,
            );
            let resp = ui
                .interact(r, ui.id().with(("block", id)), Sense::click_and_drag())
                .on_hover_text(if take.audio {
                    format!(
                        "{}\n{:.1} bars of audio, made {}\n{}\nPlayed from the plugin's output; T switches takes",
                        take.name,
                        arr.len(&b) / arr.bar_beats(),
                        take.date,
                        short(&take.file)
                    )
                } else {
                    format!(
                        "{}\n{:.1} bars, {} notes, recorded {}{}\n{}\nDouble-click to edit its notes; double-click the lines along the bottom to edit those controllers; Shift+click picks more",
                        take.name,
                        arr.len(&b) / arr.bar_beats(),
                        take.notes,
                        take.date,
                        match ccs.as_ref().filter(|c| !c.is_empty()) {
                            Some(c) => format!(
                                "\nControllers: {}",
                                c.iter().map(|(l, _)| l.name()).collect::<Vec<_>>().join(", ")
                            ),
                            None => String::new(),
                        },
                        short(&take.file)
                    )
                });
            // Its edges trim it.
            let edge = |x: f32| {
                if x - r.left() < EDGE && r.width() > 3.0 * EDGE {
                    Some(true)
                } else if r.right() - x < EDGE {
                    Some(false)
                } else {
                    None
                }
            };
            if let Some(h) = resp.hover_pos() {
                if edge(h.x).is_some() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                }
            }
            let add = ui.input(|i| i.modifiers.shift || i.modifiers.command);
            if resp.clicked() && add && self.picked.is_some() && self.picked != Some(id) {
                // Shift or Ctrl+click picks it as well, or lets it go.
                if let Some(k) = self.more.iter().position(|m| *m == id) {
                    self.more.remove(k);
                } else {
                    self.more.push(id);
                }
            } else if resp.clicked() || (resp.drag_started() && !self.more.contains(&id)) {
                self.picked = Some(id);
                self.more.clear();
                self.lane = i;
            }
            if resp.double_clicked() && take.audio {
                self.lanes.say(Some(
                    "That's an audio take: its notes are in the block's other take (T).".into(),
                ));
            } else if resp.double_clicked() {
                // Low in the block, where the controllers are drawn: the
                // editor opens on the first of them.
                let low = resp
                    .interact_pointer_pos()
                    .is_some_and(|p| p.y > r.bottom() - (r.height() - 16.0) * 0.45);
                let lane = ccs
                    .as_ref()
                    .and_then(|c| c.first())
                    .map(|c| c.0)
                    .filter(|_| low);
                let open = match lane {
                    Some(l) => crate::midi_editor::MidiEditor::open_on(id, &take, l),
                    None => crate::midi_editor::MidiEditor::open(id, &take),
                };
                match open {
                    Ok(ed) => self.editor = Some(ed),
                    Err(e) => self.lanes.say(Some(e)),
                }
            }
            if resp.drag_started() {
                if let Some(p) = resp.interact_pointer_pos() {
                    match edge(p.x) {
                        Some(left) => self.trim = Some((id, left)),
                        None => self.drag = Some((id, beat_of(p.x) - b.start)),
                    }
                }
            }
            if let (Some((t, left)), true, Some(p)) =
                (self.trim, resp.dragged(), resp.interact_pointer_pos())
            {
                if t == id {
                    let mut at = beat_of(p.x).max(0.0);
                    if arr.snap {
                        at = at.round();
                    }
                    let end = arr.end(&b);
                    let min = 0.25;
                    if let Some(x) = arr.blocks.iter_mut().find(|x| x.id == id) {
                        if left {
                            // Not before the take's start, nor past its end.
                            let at = at.clamp(b.start - b.offset, end - min);
                            x.offset = b.offset + (at - b.start);
                            x.start = at;
                            x.length = Some(end - at);
                        } else {
                            let room = take.beats - b.offset;
                            x.length = Some((at - b.start).clamp(min, room.max(min)));
                        }
                    }
                }
            }
            if resp.drag_stopped() {
                self.trim = None;
            }
            if resp.dragged() && self.trim.is_none() {
                if let (Some((d, grab)), Some(p)) = (self.drag, resp.interact_pointer_pos()) {
                    if d == id {
                        let mut start = (beat_of(p.x) - grab).max(0.0);
                        if arr.snap {
                            start = start.round();
                        }
                        // Up or down a lane, by where the pointer is.
                        let lanes = arr.lanes.len() as i64;
                        let lane = (i as i64 + ((p.y - rect.center().y) / LANE).round() as i64)
                            .clamp(0, lanes - 1) as usize;
                        if let Some(b) = arr.blocks.iter_mut().find(|b| b.id == id) {
                            b.start = start;
                            b.lane = lane;
                        }
                    }
                }
            }
            if resp.drag_stopped() {
                self.drag = None;
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Icon {
    Start,
    End,
    Play,
    Pause,
    Stop,
    Rec,
}

/// A transport button with a painted symbol; `on` lights it.
fn icon(ui: &mut Ui, which: Icon, on: bool, pal: &Palette) -> egui::Response {
    let r = ui.add(
        egui::Button::new("")
            .min_size(egui::vec2(30.0, 24.0))
            .selected(on),
    );
    let c = r.rect.center();
    let p = ui.painter();
    let color = match which {
        Icon::Rec => REC,
        Icon::Play if on => crate::theme::POSITIVE,
        _ => pal.text,
    };
    match which {
        Icon::Start => {
            p.rect_filled(
                Rect::from_center_size(c - egui::vec2(5.0, 0.0), egui::vec2(2.0, 10.0)),
                0.0,
                color,
            );
            p.add(egui::Shape::convex_polygon(
                vec![
                    c + egui::vec2(5.0, -5.0),
                    c + egui::vec2(5.0, 5.0),
                    c + egui::vec2(-3.0, 0.0),
                ],
                color,
                Stroke::NONE,
            ));
        }
        Icon::End => {
            p.rect_filled(
                Rect::from_center_size(c + egui::vec2(5.0, 0.0), egui::vec2(2.0, 10.0)),
                0.0,
                color,
            );
            p.add(egui::Shape::convex_polygon(
                vec![
                    c + egui::vec2(-5.0, -5.0),
                    c + egui::vec2(3.0, 0.0),
                    c + egui::vec2(-5.0, 5.0),
                ],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Pause => {
            for dx in [-3.0, 3.0] {
                p.rect_filled(
                    Rect::from_center_size(c + egui::vec2(dx, 0.0), egui::vec2(3.5, 11.0)),
                    1.0,
                    color,
                );
            }
        }
        Icon::Play => {
            p.add(egui::Shape::convex_polygon(
                vec![
                    c + egui::vec2(-4.0, -6.0),
                    c + egui::vec2(-4.0, 6.0),
                    c + egui::vec2(6.0, 0.0),
                ],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Stop => {
            p.rect_filled(
                Rect::from_center_size(c, egui::vec2(10.0, 10.0)),
                1.0,
                color,
            );
        }
        Icon::Rec => {
            p.circle_filled(c, 5.5, color);
        }
    }
    r
}

/// A small lit-when-on button for a lane's header.
fn toggle(ui: &mut Ui, text: &str, on: &mut bool, lit: Color32, pal: &Palette) -> egui::Response {
    let (fill, color) = if *on {
        (lit, Color32::WHITE)
    } else {
        (pal.button, pal.dim)
    };
    let r = ui.add(
        egui::Button::new(RichText::new(text).strong().color(color))
            .fill(fill)
            .min_size(egui::vec2(24.0, 20.0)),
    );
    if r.clicked() {
        *on = !*on;
    }
    r
}

/// Where a dragged take would land.
fn p_line(ui: &Ui, rect: Rect, x: f32, pal: &Palette) {
    ui.painter().rect_stroke(
        rect,
        3.0,
        Stroke::new(2.0_f32, pal.accent),
        egui::StrokeKind::Inside,
    );
    ui.painter().line_segment(
        [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())],
        Stroke::new(2.0_f32, pal.accent),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_show_the_controllers_that_move_busiest_first() {
        let events = vec![
            (0.0, vec![0xB0, 7, 100]),
            (0.0, vec![0x90, 60, 100]),
            (0.5, vec![0xB0, 1, 0]),
            (1.0, vec![0xB0, 1, 127]),
            (1.5, vec![0xB0, 1, 64]),
            (2.0, vec![0xE0, 0x00, 0x40]),
            (2.5, vec![0xE0, 0x7F, 0x7F]),
            (3.0, vec![0x80, 60, 0]),
        ];
        let c = controllers(&events);
        // The volume set once isn't drawn.
        assert_eq!(
            c.iter().map(|x| x.0).collect::<Vec<_>>(),
            vec![CcLane::Cc(1), CcLane::PitchBend]
        );
        assert_eq!(c[0].1[1], (1.0, 1.0));
        assert!((c[1].1[0].1 - 0.5).abs() < 0.01);
    }
}
