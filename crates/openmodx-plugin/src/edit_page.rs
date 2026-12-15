//! The Editor page: open a MODX or Montage library file (.X8U, .X8L, .X8A,
//! .X7U, .X7L, .X7A), look through what it holds, see each waveform's key
//! and velocity zones and their sound, and save the sounds as WAV files.
//!
//! Files are only read here; nothing is written to them or to the MODX.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::sync::Arc;

use nih_plug_egui::egui::{self, pos2, vec2, Color32, Rect, RichText, Sense, Stroke, Ui};
use ysfc::wave::{key_name, Loop, Zone};
use ysfc::{File, Kind, Waveform};

use crate::theme::Palette;

/// The extensions of the files this page opens.
const EXTS: [&str; 6] = ["X8U", "X8L", "X8A", "X7U", "X7L", "X7A"];

/// A file read in.
pub struct Opened {
    pub path: PathBuf,
    pub file: File,
    pub waves: Vec<Waveform>,
}

impl Opened {
    pub fn read(path: &Path) -> Result<Opened, String> {
        let raw = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let file = File::read(&raw).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(Opened {
            path: path.to_path_buf(),
            waves: file.waveforms(),
            file,
        })
    }

    fn sound(&self, wave: usize) -> Option<&[u8]> {
        self.file.data(Kind::Sound).get(wave).copied()
    }
}

/// What the left side has picked.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Show {
    Kind(Kind),
    Wave(usize),
}

enum Job {
    Choose(Receiver<Option<PathBuf>>),
    Open(Receiver<Result<Opened, String>>),
    /// Saving WAVs: which zones, once a folder is chosen.
    ChooseFolder(Receiver<Option<PathBuf>>, usize, Option<usize>),
    Export(Receiver<String>),
}

/// A zone's sound drawn small: per column, each channel's lowest and
/// highest sample.
struct Peaks {
    wave: usize,
    zone: usize,
    channels: Vec<Vec<(f32, f32)>>,
}

#[derive(Default)]
pub struct EditPage {
    path_text: String,
    opened: Option<Arc<Opened>>,
    job: Option<Job>,
    message: Option<String>,
    show: Option<Show>,
    zone: usize,
    peaks: Option<Peaks>,
}

impl EditPage {
    pub fn ui(&mut self, ui: &mut Ui, pal: &Palette) {
        self.poll(ui.ctx());
        self.top(ui, pal);
        let Some(op) = self.opened.clone() else {
            ui.add_space(24.0);
            ui.label(
                RichText::new(
                    "Open a MODX or Montage file (.X8U, .X8L, .X8A, .X7U, .X7L or .X7A) \
                     to see what it holds: its Performances, Live Sets and waveforms. \
                     Opening a file changes nothing.",
                )
                .color(pal.dim),
            );
            return;
        };
        ui.add_space(8.0);
        egui::SidePanel::left("edit-contents")
            .resizable(true)
            .default_width(240.0)
            .width_range(180.0..=420.0)
            .frame(egui::Frame::NONE.inner_margin(egui::Margin {
                right: 12,
                ..Default::default()
            }))
            .show_inside(ui, |ui| self.contents(ui, &op, pal));
        egui::ScrollArea::vertical()
            .id_salt("edit-main")
            .auto_shrink([false, false])
            .show(ui, |ui| match self.show {
                Some(Show::Wave(i)) if i < op.waves.len() => self.wave(ui, &op, i, pal),
                Some(Show::Kind(k)) => list(ui, &op, k, pal),
                _ => {
                    ui.label(RichText::new("Pick something on the left.").color(pal.dim));
                }
            });
    }

    fn busy(&self) -> bool {
        self.job.is_some()
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let Some(job) = self.job.take() else { return };
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
        use std::sync::mpsc::TryRecvError::Empty;
        match job {
            Job::Choose(rx) => match rx.try_recv() {
                Err(Empty) => self.job = Some(Job::Choose(rx)),
                Ok(Some(path)) => self.open(path),
                _ => {}
            },
            Job::Open(rx) => match rx.try_recv() {
                Err(Empty) => self.job = Some(Job::Open(rx)),
                Ok(Ok(op)) => {
                    self.message = None;
                    self.path_text = op.path.display().to_string();
                    self.show = op
                        .file
                        .kinds()
                        .into_iter()
                        .find(|k| *k != Kind::System)
                        .map(Show::Kind);
                    if !op.waves.is_empty() {
                        self.show = Some(Show::Wave(0));
                    }
                    self.zone = 0;
                    self.peaks = None;
                    self.opened = Some(Arc::new(op));
                }
                Ok(Err(e)) => self.message = Some(e),
                Err(_) => {}
            },
            Job::ChooseFolder(rx, wave, zone) => match rx.try_recv() {
                Err(Empty) => self.job = Some(Job::ChooseFolder(rx, wave, zone)),
                Ok(Some(dir)) => {
                    if let Some(op) = self.opened.clone() {
                        let (tx, rx) = std::sync::mpsc::channel();
                        let _ = std::thread::Builder::new()
                            .name("openmodx-export".into())
                            .spawn(move || {
                                let _ = tx.send(export(&op, wave, zone, &dir));
                            });
                        self.job = Some(Job::Export(rx));
                    }
                }
                _ => {}
            },
            Job::Export(rx) => match rx.try_recv() {
                Err(Empty) => self.job = Some(Job::Export(rx)),
                Ok(m) => self.message = Some(m),
                Err(_) => {}
            },
        }
    }

    /// Starts reading `path`.
    pub fn open(&mut self, path: PathBuf) {
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = std::thread::Builder::new()
            .name("openmodx-open".into())
            .spawn(move || {
                let _ = tx.send(Opened::read(&path));
            });
        self.job = Some(Job::Open(rx));
    }

    fn top(&mut self, ui: &mut Ui, pal: &Palette) {
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!self.busy(), egui::Button::new("Open a file…"))
                .on_hover_text("A MODX or Montage file: .X8U, .X8L, .X8A, .X7U, .X7L or .X7A")
                .clicked()
            {
                let (tx, rx) = std::sync::mpsc::channel();
                let _ = std::thread::Builder::new()
                    .name("openmodx-choose".into())
                    .spawn(move || {
                        let chosen = crate::desktop::choose_any(
                            "Open a MODX or Montage file",
                            "MODX and Montage files",
                            &EXTS,
                        );
                        let _ = tx.send(chosen.ok().flatten());
                    });
                self.job = Some(Job::Choose(rx));
            }
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.path_text)
                    .hint_text("or type its path and press Enter")
                    .desired_width((ui.available_width() - 40.0).max(120.0)),
            );
            if field.lost_focus()
                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                && !self.path_text.trim().is_empty()
                && !self.busy()
            {
                self.open(PathBuf::from(self.path_text.trim()));
            }
            if self.busy() {
                ui.spinner();
            }
        });
        if let Some(m) = &self.message {
            ui.add_space(4.0);
            ui.label(RichText::new(m).color(pal.dim));
        }
    }

    fn contents(&mut self, ui: &mut Ui, op: &Opened, pal: &Palette) {
        let name = op
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        ui.label(RichText::new(name).strong());
        ui.label(
            RichText::new(format!(
                "{} file, version {}",
                ysfc::instrument_of(&op.path).unwrap_or(op.file.instrument()),
                op.file.version()
            ))
            .color(pal.dim),
        );
        ui.add_space(8.0);
        egui::ScrollArea::vertical()
            .id_salt("edit-contents-list")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for kind in op.file.kinds() {
                    if matches!(kind, Kind::Waveform | Kind::Sound) {
                        continue;
                    }
                    let n = op.file.entries(kind).len();
                    let text = format!("{} ({n})", kind.name());
                    if list_row(ui, self.show == Some(Show::Kind(kind)), text).clicked() {
                        self.show = Some(Show::Kind(kind));
                    }
                }
                if op.waves.is_empty() {
                    return;
                }
                ui.add_space(10.0);
                ui.label(RichText::new(format!("Waveforms ({})", op.waves.len())).strong());
                for (i, w) in op.waves.iter().enumerate() {
                    let text = format!("{:>4}  {}", w.number(), w.name.trim());
                    if list_row(ui, self.show == Some(Show::Wave(i)), text).clicked() {
                        self.show = Some(Show::Wave(i));
                        self.zone = 0;
                    }
                }
            });
    }

    fn wave(&mut self, ui: &mut Ui, op: &Arc<Opened>, i: usize, pal: &Palette) {
        let w = &op.waves[i];
        let zones = w.zones();
        if self.zone >= zones.len() {
            self.zone = 0;
        }
        ui.heading(w.name.trim());
        let bank = match w.bank() {
            1 => "User".to_string(),
            b => format!("Library {}", b.saturating_sub(1)),
        };
        ui.label(
            RichText::new(format!(
                "{bank} {} · {} keybanks in {} zones",
                w.number(),
                w.keybanks.len(),
                zones.len()
            ))
            .color(pal.dim),
        );
        if w.sounds.is_none() {
            ui.label(
                RichText::new("This waveform's sound is damaged or missing in the file.")
                    .color(crate::theme::NEUTRAL),
            );
        }
        ui.add_space(8.0);
        if let Some(z) = keymap(ui, w, &zones, self.zone, pal) {
            self.zone = z;
        }
        ui.add_space(10.0);
        self.zone_table(ui, w, &zones, pal);
        let Some(zone) = zones.get(self.zone) else {
            return;
        };
        ui.add_space(10.0);
        let k = w.keybanks[zone.keybanks[0]];
        ui.label(RichText::new(format!("Zone {}", self.zone + 1)).strong());
        let loop_text = match k.looping() {
            Loop::Off => "no loop".to_string(),
            Loop::Forward => format!("loops {} .. {}", k.loop_start(), k.end()),
            Loop::Backward => format!("loops backward {} .. {}", k.loop_start(), k.end()),
            Loop::Other(v) => format!("loop mode {v}"),
        };
        ui.label(
            RichText::new(format!(
                "{} samples at {} Hz ({:.2} s), starts at {}, {loop_text}",
                k.length(),
                k.rate(),
                k.length() as f32 / k.rate().max(1) as f32,
                k.start()
            ))
            .color(pal.dim),
        );
        ui.add_space(4.0);
        let fresh = matches!(&self.peaks, Some(p) if p.wave == i && p.zone == self.zone);
        if !fresh {
            self.peaks = op
                .sound(i)
                .and_then(|s| peaks(w, s, zone, 1200))
                .map(|channels| Peaks {
                    wave: i,
                    zone: self.zone,
                    channels,
                });
        }
        match &self.peaks {
            Some(p) => picture(ui, &p.channels, k, pal),
            None => {
                ui.label(
                    RichText::new(if k.plain() {
                        "Its sound can't be read."
                    } else {
                        "Its sound is compressed, which can't be read yet."
                    })
                    .color(pal.dim),
                );
            }
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let free = !self.busy() && w.sounds.is_some();
            if ui
                .add_enabled(free, egui::Button::new("Save this zone as WAV…"))
                .on_hover_text("Saves it in a folder you choose, with its root key and loop")
                .clicked()
            {
                self.choose_folder(i, Some(self.zone));
            }
            if ui
                .add_enabled(free, egui::Button::new("Save every zone as WAV…"))
                .on_hover_text("One WAV file a zone, named by its keys and velocities")
                .clicked()
            {
                self.choose_folder(i, None);
            }
        });
    }

    fn choose_folder(&mut self, wave: usize, zone: Option<usize>) {
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = std::thread::Builder::new()
            .name("openmodx-choose".into())
            .spawn(move || {
                let chosen = crate::desktop::choose_folder("Where to save the WAV files");
                let _ = tx.send(chosen.ok().flatten());
            });
        self.job = Some(Job::ChooseFolder(rx, wave, zone));
    }

    fn zone_table(&mut self, ui: &mut Ui, w: &Waveform, zones: &[Zone], pal: &Palette) {
        egui::ScrollArea::vertical()
            .id_salt("edit-zones")
            .max_height(220.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                egui::Grid::new("edit-zone-grid")
                    .striped(true)
                    .spacing(vec2(14.0, 4.0))
                    .show(ui, |ui| {
                        for h in [
                            "", "Keys", "Velocity", "Root", "", "Level", "Pan", "Tune", "Loop",
                        ] {
                            ui.label(RichText::new(h).color(pal.dim));
                        }
                        ui.end_row();
                        for (n, z) in zones.iter().enumerate() {
                            let k = w.keybanks[z.keybanks[0]];
                            let picked = n == self.zone;
                            if ui.selectable_label(picked, format!("{}", n + 1)).clicked() {
                                self.zone = n;
                            }
                            let (lo, hi) = k.keys();
                            let (vlo, vhi) = k.velocities();
                            ui.label(format!("{} – {}", key_name(lo), key_name(hi)));
                            ui.label(format!("{vlo} – {vhi}"));
                            ui.label(key_name(k.root()));
                            ui.label(if z.keybanks.len() == 2 {
                                "stereo"
                            } else {
                                "mono"
                            });
                            ui.label(format!("{:+.1} dB", k.level_db()));
                            ui.label(
                                z.keybanks
                                    .iter()
                                    .map(|&i| pan_text(w.keybanks[i].pan()))
                                    .collect::<Vec<_>>()
                                    .join(" / "),
                            );
                            ui.label(format!("{:+} {:+}", k.coarse(), k.fine()));
                            ui.label(match k.looping() {
                                Loop::Off => "off",
                                Loop::Forward => "forward",
                                Loop::Backward => "backward",
                                Loop::Other(_) => "?",
                            });
                            ui.end_row();
                        }
                    });
            });
    }
}

fn pan_text(p: i8) -> String {
    match p {
        0 => "centre".into(),
        p if p < 0 => format!("L{}", -p),
        p => format!("R{p}"),
    }
}

/// The entries of one kind, by name.
fn list(ui: &mut Ui, op: &Opened, kind: Kind, pal: &Palette) {
    ui.heading(kind.name());
    ui.add_space(6.0);
    let entries = op.file.entries(kind);
    if entries.is_empty() {
        ui.label(RichText::new("None.").color(pal.dim));
        return;
    }
    egui::Grid::new(("edit-list", kind))
        .striped(true)
        .spacing(vec2(16.0, 4.0))
        .show(ui, |ui| {
            for e in entries {
                ui.label(RichText::new(place(e.program)).color(pal.dim));
                ui.label(e.label());
                let title = ysfc::text(&e.title);
                ui.label(RichText::new(title.trim()).color(pal.dim));
                ui.end_row();
            }
        });
}

/// Where an entry sits: a Performance's bank and number (bank 1 is the
/// first User bank, or the first bank of a Library file), else its number.
fn place(program: u32) -> String {
    let (mm, nn) = ((program >> 8) & 0xFF, program & 0xFF);
    if program >> 16 == 0x3F && mm >= 0x20 {
        format!("{}:{}", mm - 0x20 + 1, nn + 1)
    } else {
        (program & 0xFFFF).to_string()
    }
}

fn list_row(ui: &mut Ui, selected: bool, text: String) -> egui::Response {
    ui.with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| {
        ui.add(egui::SelectableLabel::new(selected, text))
    })
    .inner
}

/// The zones drawn over keys (across) and velocity (up); a click picks
/// one.
fn keymap(
    ui: &mut Ui,
    w: &Waveform,
    zones: &[Zone],
    picked: usize,
    pal: &Palette,
) -> Option<usize> {
    let width = (ui.available_width() - 14.0).max(256.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 150.0), Sense::click());
    let p = ui.painter_at(rect.expand(1.0));
    let map = Rect::from_min_max(rect.min, pos2(rect.max.x, rect.max.y - 16.0));
    p.rect_filled(map, 3.0, pal.view);
    let key_w = map.width() / 128.0;
    let x = |k: f32| map.min.x + k * key_w;
    let y = |v: f32| map.max.y - (v - 1.0) / 126.0 * map.height();
    for k in (0..128).step_by(12) {
        p.line_segment(
            [pos2(x(k as f32), map.min.y), pos2(x(k as f32), map.max.y)],
            Stroke::new(1.0_f32, pal.grid),
        );
        p.text(
            pos2(x(k as f32) + 2.0, rect.max.y - 1.0),
            egui::Align2::LEFT_BOTTOM,
            key_name(k),
            egui::FontId::proportional(10.0),
            pal.dim,
        );
    }
    let rects: Vec<Rect> = zones
        .iter()
        .map(|z| {
            let k = w.keybanks[z.keybanks[0]];
            let (lo, hi) = k.keys();
            let (vlo, vhi) = k.velocities();
            Rect::from_min_max(
                pos2(x(lo as f32), y(vhi as f32)),
                pos2(
                    x(hi as f32 + 1.0),
                    y(vlo.max(1) as f32 - 1.0).min(map.max.y),
                ),
            )
        })
        .collect();
    let fill =
        |a: u8| Color32::from_rgba_unmultiplied(pal.accent.r(), pal.accent.g(), pal.accent.b(), a);
    for (n, r) in rects.iter().enumerate() {
        if n != picked {
            p.rect(
                r.shrink(0.5),
                1.0,
                fill(35),
                Stroke::new(1.0_f32, fill(160)),
                egui::StrokeKind::Inside,
            );
        }
    }
    if let Some(r) = rects.get(picked) {
        p.rect(
            r.shrink(0.5),
            1.0,
            fill(120),
            Stroke::new(1.5_f32, pal.accent),
            egui::StrokeKind::Inside,
        );
    }
    p.rect_stroke(
        map,
        3.0,
        Stroke::new(1.0_f32, pal.line),
        egui::StrokeKind::Inside,
    );
    let hover = response.hover_pos();
    if let Some(at) = hover {
        if map.contains(at) {
            let key = ((at.x - map.min.x) / key_w).clamp(0.0, 127.0) as u8;
            let vel = (1.0 + (map.max.y - at.y) / map.height() * 126.0).round() as u8;
            response
                .clone()
                .on_hover_text(format!("{} · velocity {vel}", key_name(key)));
        }
    }
    if response.clicked() {
        let at = response.interact_pointer_pos()?;
        return rects.iter().rposition(|r| r.contains(at));
    }
    None
}

/// Each channel's lowest and highest sample in `columns` columns.
fn peaks(w: &Waveform, sound: &[u8], zone: &Zone, columns: usize) -> Option<Vec<Vec<(f32, f32)>>> {
    if !w.keybanks.get(*zone.keybanks.first()?)?.plain() {
        return None;
    }
    zone.keybanks
        .iter()
        .map(|&k| {
            let s = w.samples(sound, k)?;
            if s.is_empty() {
                return Some(Vec::new());
            }
            let per = s.len().div_ceil(columns).max(1);
            Some(
                s.chunks(per)
                    .map(|c| {
                        let lo = *c.iter().min().unwrap() as f32 / 32768.0;
                        let hi = *c.iter().max().unwrap() as f32 / 32768.0;
                        (lo, hi)
                    })
                    .collect(),
            )
        })
        .collect()
}

/// The sound's picture, a band a channel, with its start, loop and end.
fn picture(ui: &mut Ui, channels: &[Vec<(f32, f32)>], k: ysfc::Keybank, pal: &Palette) {
    let width = (ui.available_width() - 14.0).max(256.0);
    let (rect, response) = ui.allocate_exact_size(
        vec2(width, 70.0 * channels.len().max(1) as f32),
        Sense::hover(),
    );
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 3.0, pal.view);
    let band = rect.height() / channels.len().max(1) as f32;
    for (c, ch) in channels.iter().enumerate() {
        let top = rect.min.y + band * c as f32;
        let mid = top + band / 2.0;
        p.line_segment(
            [pos2(rect.min.x, mid), pos2(rect.max.x, mid)],
            Stroke::new(1.0_f32, pal.grid),
        );
        let n = ch.len().max(1) as f32;
        for (i, (lo, hi)) in ch.iter().enumerate() {
            let x = rect.min.x + (i as f32 + 0.5) / n * rect.width();
            p.line_segment(
                [
                    pos2(x, mid - hi * band * 0.48),
                    pos2(x, mid - lo * band * 0.48 + 0.5),
                ],
                Stroke::new((rect.width() / n).max(1.0), pal.accent),
            );
        }
    }
    let len = k.length().max(1) as f32;
    let at = |s: u32| rect.min.x + (s as f32 / len).min(1.0) * rect.width();
    let mark = |s: u32, color: Color32| {
        p.line_segment(
            [pos2(at(s), rect.min.y), pos2(at(s), rect.max.y)],
            Stroke::new(1.5_f32, color),
        );
    };
    mark(k.start(), crate::theme::POSITIVE);
    if k.looping() != Loop::Off {
        mark(k.loop_start(), crate::theme::NEUTRAL);
        mark(k.end(), crate::theme::NEUTRAL);
    }
    p.rect_stroke(
        rect,
        3.0,
        Stroke::new(1.0_f32, pal.line),
        egui::StrokeKind::Inside,
    );
    response.on_hover_text("Green: where it starts. Orange: the loop.");
}

/// Saves a waveform's zones as WAV files in a folder of their own in
/// `dir`; what happened, to show.
fn export(op: &Opened, wave: usize, zone: Option<usize>, dir: &Path) -> String {
    let Some(w) = op.waves.get(wave) else {
        return "That waveform is gone.".into();
    };
    let Some(sound) = op.sound(wave) else {
        return "Its sound is missing from the file.".into();
    };
    let zones: Vec<Zone> = match zone {
        Some(z) => w.zones().into_iter().skip(z).take(1).collect(),
        None => w.zones(),
    };
    let mut saved = 0;
    let mut skipped = 0;
    for z in &zones {
        let Some(s) = w.zone_sound(sound, z) else {
            skipped += 1;
            continue;
        };
        let file = dir.join(w.zone_file_name(z));
        if let Err(e) = std::fs::write(&file, s.write()) {
            return format!("{}: {e}", file.display());
        }
        saved += 1;
    }
    let mut m = format!(
        "Saved {saved} WAV file{} in {}.",
        if saved == 1 { "" } else { "s" },
        dir.display()
    );
    if skipped > 0 {
        m.push_str(&format!(" {skipped} couldn't be read."));
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places() {
        assert_eq!(place(0x3f2000), "1:1");
        assert_eq!(place(0x3f217f), "2:128");
        assert_eq!(place(0x10003), "3");
    }
}
