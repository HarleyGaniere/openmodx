//! The Editor page: MODX and Montage library files (.X8U, .X8L, .X8A,
//! .X7U, .X7L, .X7A). Open one and look through what it holds, or start a
//! new one; make waveforms from WAV files, set each zone's keys,
//! velocities, root, level, pan, tuning and loop, and save the result as a
//! new file to load on the MODX from a USB stick. Zones can be saved as WAV
//! too.
//!
//! Nothing is written anywhere until Save as, and nothing is sent to the
//! MODX.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::sync::Arc;

use nih_plug_egui::egui::{self, pos2, vec2, Color32, Rect, RichText, Sense, Stroke, Ui};
use ysfc::build::{MAX_KEYBANKS, MODX_VERSION, MONTAGE_VERSION, NO_CATEGORY};
use ysfc::import::{ranges, root_from_name, Take};
use ysfc::wav::Sound;
use ysfc::wave::{key_name, Loop, Zone};
use ysfc::{File, Keybank, Kind, Waveform};

use crate::audition::{Audition, Voice};
use crate::theme::Palette;

/// The extensions of the files this page opens.
const EXTS: [&str; 6] = ["X8U", "X8L", "X8A", "X7U", "X7L", "X7A"];

/// The kinds of new file.
const NEW_FILES: [(&str, &str); 4] = [
    ("MODX User file (.X8U)", "X8U"),
    ("MODX Library file (.X8L)", "X8L"),
    ("Montage User file (.X7U)", "X7U"),
    ("Montage Library file (.X7L)", "X7L"),
];

/// A file being looked at or changed.
pub struct Opened {
    /// Where it was read from or last saved; `None` for a new file.
    pub path: Option<PathBuf>,
    /// Its extension, upper case.
    pub ext: String,
    pub file: File,
    pub waves: Vec<Waveform>,
    /// Changed since it was read or saved.
    pub changed: bool,
}

impl Opened {
    pub fn read(path: &Path) -> Result<Opened, String> {
        let raw = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let file = File::read(&raw).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(Opened {
            path: Some(path.to_path_buf()),
            ext: ext_of(path),
            waves: file.waveforms(),
            file,
            changed: false,
        })
    }

    /// A new, empty file.
    pub fn new(ext: &str) -> Opened {
        let version = if ext.starts_with("X8") {
            MODX_VERSION
        } else {
            MONTAGE_VERSION
        };
        Opened {
            path: None,
            ext: ext.to_string(),
            file: File::new(version),
            waves: Vec::new(),
            changed: false,
        }
    }

    pub fn name(&self) -> String {
        match &self.path {
            Some(p) => p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            None => format!("New file.{}", self.ext),
        }
    }

    fn instrument(&self) -> &'static str {
        if self.ext.starts_with("X8") {
            "MODX"
        } else if self.ext.starts_with("X7") {
            "Montage"
        } else {
            self.file.instrument()
        }
    }

    fn sound(&self, wave: usize) -> Option<&[u8]> {
        self.file.data(Kind::Sound).get(wave).copied()
    }

    /// Every keybank's samples of a waveform, if they can all be read.
    fn samples(&self, wave: usize) -> Option<Vec<Vec<i16>>> {
        let w = self.waves.get(wave)?;
        let sound = self.sound(wave)?;
        (0..w.keybanks.len()).map(|k| w.samples(sound, k)).collect()
    }

    /// The name offered when saving.
    fn save_name(&self) -> String {
        match &self.path {
            Some(p) if !self.changed => p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            Some(p) => format!(
                "{} edited.{}",
                p.file_stem()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                self.ext
            ),
            None => format!("New waveforms.{}", self.ext),
        }
    }
}

fn ext_of(path: &Path) -> String {
    path.extension()
        .map(|e| e.to_string_lossy().to_ascii_uppercase())
        .unwrap_or_default()
}

/// What the left side has picked.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Show {
    Kind(Kind),
    Wave(usize),
}

/// Where WAV files go once read.
#[derive(Clone, Copy)]
enum Into {
    NewWaveform,
    Zones(usize),
}

enum Job {
    Choose(Receiver<Option<PathBuf>>),
    Open(Receiver<Result<Opened, String>>),
    /// Saving WAVs: which zones, once a folder is chosen.
    ChooseFolder(Receiver<Option<PathBuf>>, usize, Option<usize>),
    Export(Receiver<String>),
    ChooseWavs(Receiver<Vec<PathBuf>>, Into),
    Import(Receiver<Result<Vec<Take>, String>>, Into),
    ChooseSave(Receiver<Option<PathBuf>>),
    Save(Receiver<Result<PathBuf, String>>),
}

/// Something that would drop unsaved changes, waiting for a yes.
enum Pending {
    Open,
    New(&'static str),
    RemoveWave(usize),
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
    pending: Option<Pending>,
    /// The waveform name being typed, and for which waveform.
    naming: Option<(usize, String)>,
    /// Changes asked for while drawing, made once the frame is drawn.
    queued: Vec<Change>,
    /// Leave out the Performance a new waveform otherwise comes with.
    no_performance: bool,
    /// Plays zones through the plugin's output.
    audition: Arc<Audition>,
    /// The key and zone held down on the keymap.
    held: Option<(u8, usize)>,
}

type Change = Box<dyn FnOnce(&mut Opened) -> Result<(), String> + Send>;

impl EditPage {
    pub fn new(audition: Arc<Audition>) -> Self {
        EditPage {
            audition,
            ..Default::default()
        }
    }

    /// Plays waveform `i`'s `zone` as `key` plays it.
    fn play(&self, op: &Opened, i: usize, zone: &Zone, key: u8) {
        let (Some(w), Some(sound)) = (op.waves.get(i), op.sound(i)) else {
            return;
        };
        let Some(&first) = zone.keybanks.first() else {
            return;
        };
        let samples: Option<Vec<Vec<i16>>> =
            zone.keybanks.iter().map(|&k| w.samples(sound, k)).collect();
        if !w.keybanks[first].plain() {
            return;
        }
        if let Some(v) = samples.and_then(|s| Voice::new(w.keybanks[first], s, key)) {
            self.audition.play(v);
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, pal: &Palette) {
        self.poll(ui.ctx());
        self.top(ui, pal);
        self.confirm(ui, pal);
        let Some(op) = self.opened.clone() else {
            ui.add_space(24.0);
            ui.label(
                RichText::new(
                    "Open a MODX or Montage file (.X8U, .X8L, .X8A, .X7U, .X7L or .X7A) \
                     to see what it holds, or start a new file and make waveforms in it \
                     from WAV files. Nothing is written until you save, and then only \
                     to the file you choose.",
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
                    ui.label(
                        RichText::new(if op.file.blocks.is_empty() {
                            "An empty file. Add a waveform from WAV files on the left."
                        } else {
                            "Pick something on the left."
                        })
                        .color(pal.dim),
                    );
                }
            });
        drop(op);
        for change in std::mem::take(&mut self.queued) {
            self.edit(change);
        }
    }

    /// Asks for a change while drawing; it's made once the frame is drawn.
    fn queue(&mut self, f: impl FnOnce(&mut Opened) -> Result<(), String> + Send + 'static) {
        self.queued.push(Box::new(f));
    }

    fn busy(&self) -> bool {
        self.job.is_some()
    }

    fn changed(&self) -> bool {
        self.opened.as_ref().is_some_and(|o| o.changed)
    }

    /// Changes the file, if no save or export is reading it just now.
    fn edit(&mut self, f: impl FnOnce(&mut Opened) -> Result<(), String>) {
        let Some(arc) = self.opened.as_mut() else {
            return;
        };
        let Some(op) = Arc::get_mut(arc) else {
            self.message = Some("The file is being saved; try again in a moment.".into());
            return;
        };
        match f(op) {
            Ok(()) => {
                op.waves = op.file.waveforms();
                op.changed = true;
            }
            Err(e) => self.message = Some(e),
        }
    }

    fn spawn<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Receiver<T> {
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = std::thread::Builder::new()
            .name("openmodx-editor".into())
            .spawn(move || {
                let _ = tx.send(f());
            });
        rx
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
                    if let Some(p) = &op.path {
                        self.path_text = p.display().to_string();
                    }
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
                    self.naming = None;
                    self.opened = Some(Arc::new(op));
                }
                Ok(Err(e)) => self.message = Some(e),
                Err(_) => {}
            },
            Job::ChooseFolder(rx, wave, zone) => match rx.try_recv() {
                Err(Empty) => self.job = Some(Job::ChooseFolder(rx, wave, zone)),
                Ok(Some(dir)) => {
                    if let Some(op) = self.opened.clone() {
                        self.job = Some(Job::Export(Self::spawn(move || {
                            export(&op, wave, zone, &dir)
                        })));
                    }
                }
                _ => {}
            },
            Job::Export(rx) => match rx.try_recv() {
                Err(Empty) => self.job = Some(Job::Export(rx)),
                Ok(m) => self.message = Some(m),
                Err(_) => {}
            },
            Job::ChooseWavs(rx, into) => match rx.try_recv() {
                Err(Empty) => self.job = Some(Job::ChooseWavs(rx, into)),
                Ok(paths) if !paths.is_empty() => {
                    self.job = Some(Job::Import(Self::spawn(move || read_wavs(&paths)), into));
                }
                _ => {}
            },
            Job::Import(rx, into) => match rx.try_recv() {
                Err(Empty) => self.job = Some(Job::Import(rx, into)),
                Ok(Ok(takes)) => self.add(takes, into),
                Ok(Err(e)) => self.message = Some(e),
                Err(_) => {}
            },
            Job::ChooseSave(rx) => match rx.try_recv() {
                Err(Empty) => self.job = Some(Job::ChooseSave(rx)),
                Ok(Some(path)) => {
                    if let Some(op) = self.opened.clone() {
                        self.job = Some(Job::Save(Self::spawn(move || save(&op, path))));
                    }
                }
                _ => {}
            },
            Job::Save(rx) => match rx.try_recv() {
                Err(Empty) => self.job = Some(Job::Save(rx)),
                Ok(Ok(path)) => {
                    self.message = Some(format!(
                        "Saved {}. Copy it to a USB stick and load it on the MODX with \
                         [UTILITY] > Contents > Load.",
                        path.display()
                    ));
                    self.path_text = path.display().to_string();
                    if let Some(op) = self.opened.as_mut().and_then(Arc::get_mut) {
                        op.ext = ext_of(&path);
                        op.path = Some(path);
                        op.changed = false;
                    }
                }
                Ok(Err(e)) => self.message = Some(e),
                Err(_) => {}
            },
        }
    }

    /// Starts reading `path`.
    pub fn open(&mut self, path: PathBuf) {
        self.job = Some(Job::Open(Self::spawn(move || Opened::read(&path))));
    }

    fn choose_open(&mut self) {
        self.job = Some(Job::Choose(Self::spawn(|| {
            crate::desktop::choose_any(
                "Open a MODX or Montage file",
                "MODX and Montage files",
                &EXTS,
            )
            .ok()
            .flatten()
        })));
    }

    fn start_new(&mut self, ext: &str) {
        self.opened = Some(Arc::new(Opened::new(ext)));
        self.path_text.clear();
        self.show = None;
        self.zone = 0;
        self.peaks = None;
        self.naming = None;
        self.message =
            Some("A new, empty file. Add a waveform from WAV files, then Save as.".into());
    }

    fn choose_wavs(&mut self, into: Into) {
        let title = match into {
            Into::NewWaveform => "WAV files for a new waveform",
            Into::Zones(_) => "WAV files to add as zones",
        };
        self.job = Some(Job::ChooseWavs(
            Self::spawn(move || {
                crate::desktop::choose_many(title, "WAV files", &["wav"]).unwrap_or_default()
            }),
            into,
        ));
    }

    fn choose_save(&mut self) {
        let Some(op) = &self.opened else { return };
        let name = op.save_name();
        let ext = op.ext.clone();
        self.job = Some(Job::ChooseSave(Self::spawn(move || {
            crate::desktop::choose_save(
                "Save the file as",
                "MODX and Montage files",
                &[ext.as_str()],
                &name,
            )
            .ok()
            .flatten()
        })));
    }

    /// Puts WAV files read in into the file.
    fn add(&mut self, mut takes: Vec<Take>, into: Into) {
        if takes.is_empty() {
            return;
        }
        let count = takes.len();
        match into {
            Into::NewWaveform => {
                let roots: Vec<u8> = takes.iter().map(|t| t.root).collect();
                for (t, (keys, vel)) in takes.iter_mut().zip(ranges(&roots)) {
                    t.keys = keys;
                    t.velocities = vel;
                }
                let name = common_name(&takes);
                let with_performance = !self.no_performance;
                let mut added = None;
                let mut perf = None;
                self.edit(|op| {
                    let (keybanks, sounds) = keybanks_of(&op.file, &takes);
                    if keybanks.len() > MAX_KEYBANKS {
                        return Err(too_many(keybanks.len()));
                    }
                    let n = op.file.add_waveform(&name, NO_CATEGORY, &keybanks, &sounds);
                    if with_performance {
                        perf = Some(op.file.add_performance(&name, n));
                    }
                    added = Some(op.file.waveforms().len() - 1);
                    Ok(())
                });
                if let Some(i) = added {
                    self.show = Some(Show::Wave(i));
                    self.zone = 0;
                    self.message = Some(format!(
                        "Made \"{name}\" from {count} WAV file{}, the keys shared out by their \
                         root notes.{}",
                        if count == 1 { "" } else { "s" },
                        match perf {
                            Some((b, n)) => format!(" A Performance plays it, at {b}:{n}."),
                            None => String::new(),
                        }
                    ));
                }
            }
            Into::Zones(i) => {
                for t in &mut takes {
                    t.keys = (t.root, t.root);
                }
                let mut done = false;
                self.edit(|op| {
                    let w = op.waves.get(i).ok_or("That waveform is gone.")?.clone();
                    let mut sounds = op.samples(i).ok_or(
                        "This waveform's sound can't be read, so nothing can be added to it.",
                    )?;
                    let (new_k, new_s) = keybanks_of(&op.file, &takes);
                    let mut keybanks = w.keybanks.clone();
                    keybanks.extend(new_k);
                    sounds.extend(new_s);
                    if keybanks.len() > MAX_KEYBANKS {
                        return Err(too_many(keybanks.len()));
                    }
                    op.file.set_waveform(i, &keybanks, &sounds);
                    done = true;
                    Ok(())
                });
                self.peaks = None;
                if done {
                    self.message =
                        Some(format!(
                        "Added {count} zone{} on {} only. \"Share the keys out\" spreads every \
                         zone over the keys by its root.",
                        if count == 1 { "" } else { "s" },
                        if count == 1 { "its root key" } else { "their root keys" }
                    ));
                }
            }
        }
    }

    fn top(&mut self, ui: &mut Ui, pal: &Palette) {
        ui.horizontal(|ui| {
            let free = !self.busy();
            if ui
                .add_enabled(free, egui::Button::new("Open a file…"))
                .on_hover_text("A MODX or Montage file: .X8U, .X8L, .X8A, .X7U, .X7L or .X7A")
                .clicked()
            {
                if self.changed() {
                    self.pending = Some(Pending::Open);
                } else {
                    self.choose_open();
                }
            }
            ui.add_enabled_ui(free, |ui| {
                ui.menu_button("New file", |ui| {
                    for (label, ext) in NEW_FILES {
                        if ui.button(label).clicked() {
                            if self.changed() {
                                self.pending = Some(Pending::New(ext));
                            } else {
                                self.start_new(ext);
                            }
                            ui.close_menu();
                        }
                    }
                });
            });
            let can_save = free && self.opened.as_ref().is_some_and(|o| !o.file.blocks.is_empty());
            if ui
                .add_enabled(can_save, egui::Button::new("Save as…"))
                .on_hover_text("Saves it as a new file; the file it came from is left as it was unless you pick it")
                .clicked()
            {
                self.choose_save();
            }
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.path_text)
                    .hint_text("or type a file's path and press Enter")
                    .desired_width((ui.available_width() - 40.0).max(120.0)),
            );
            if field.lost_focus()
                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                && !self.path_text.trim().is_empty()
                && free
            {
                if self.changed() {
                    self.pending = Some(Pending::Open);
                } else {
                    self.open(PathBuf::from(self.path_text.trim()));
                }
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

    fn confirm(&mut self, ui: &mut Ui, pal: &Palette) {
        let Some(pending) = &self.pending else { return };
        let (title, text, yes) = match pending {
            Pending::Open | Pending::New(_) => (
                "Drop the changes?".to_string(),
                format!(
                    "The changes to {} aren't saved. Drop them?",
                    self.opened.as_ref().map(|o| o.name()).unwrap_or_default()
                ),
                "Drop them",
            ),
            Pending::RemoveWave(i) => {
                let name = self
                    .opened
                    .as_ref()
                    .and_then(|o| o.waves.get(*i))
                    .map(|w| w.name.trim().to_string())
                    .unwrap_or_default();
                let perfs = self
                    .opened
                    .as_ref()
                    .map_or(0, |o| o.file.entries(Kind::Performance).len());
                (
                    format!("Remove \"{name}\"?"),
                    if perfs > 0 {
                        "It goes from this copy of the file only. Performances in the file that \
                         play it will be missing it."
                            .to_string()
                    } else {
                        "It goes from this copy of the file only.".to_string()
                    },
                    "Remove it",
                )
            }
        };
        let mut answer = None;
        egui::Modal::new(egui::Id::new("edit-confirm")).show(ui.ctx(), |ui| {
            ui.set_width(420.0);
            ui.label(RichText::new(title).size(17.0).color(pal.text));
            ui.add_space(6.0);
            ui.label(text);
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button(yes).clicked() {
                    answer = Some(true);
                }
                if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    answer = Some(false);
                }
            });
        });
        match answer {
            Some(true) => match self.pending.take() {
                Some(Pending::Open) => {
                    if let Some(op) = self.opened.as_mut().and_then(Arc::get_mut) {
                        op.changed = false;
                    }
                    if self.path_text.trim().is_empty()
                        || self
                            .opened
                            .as_ref()
                            .and_then(|o| o.path.as_ref())
                            .map(|p| p.display().to_string())
                            == Some(self.path_text.trim().to_string())
                    {
                        self.choose_open();
                    } else {
                        self.open(PathBuf::from(self.path_text.trim()));
                    }
                }
                Some(Pending::New(ext)) => self.start_new(ext),
                Some(Pending::RemoveWave(i)) => {
                    self.peaks = None;
                    self.edit(|op| {
                        op.file.remove_waveform(i);
                        Ok(())
                    });
                    let left = self.opened.as_ref().map_or(0, |o| o.waves.len());
                    self.show = (left > 0).then(|| Show::Wave(i.min(left - 1)));
                    self.zone = 0;
                }
                None => {}
            },
            Some(false) => self.pending = None,
            None => {}
        }
    }

    fn contents(&mut self, ui: &mut Ui, op: &Opened, pal: &Palette) {
        ui.label(
            RichText::new(format!(
                "{}{}",
                op.name(),
                if op.changed { " •" } else { "" }
            ))
            .strong(),
        )
        .on_hover_text(if op.changed {
            "Changed, not saved yet"
        } else {
            ""
        });
        ui.label(
            RichText::new(format!(
                "{} file, version {}",
                op.instrument(),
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
                ui.add_space(10.0);
                ui.label(RichText::new(format!("Waveforms ({})", op.waves.len())).strong());
                for (i, w) in op.waves.iter().enumerate() {
                    let text = format!("{:>4}  {}", w.number(), w.name.trim());
                    if list_row(ui, self.show == Some(Show::Wave(i)), text).clicked() {
                        self.show = Some(Show::Wave(i));
                        self.zone = 0;
                    }
                }
                ui.add_space(6.0);
                if ui
                    .add_enabled(!self.busy(), egui::Button::new("Add a waveform from WAVs…"))
                    .on_hover_text(
                        "Each WAV file becomes a zone. Its root note comes from the WAV itself, \
                         else from a note in its name (\"Piano C3.wav\"; C3 is middle C), else C3.",
                    )
                    .clicked()
                {
                    self.choose_wavs(Into::NewWaveform);
                }
                let mut with = !self.no_performance;
                ui.checkbox(&mut with, "Make a Performance too")
                    .on_hover_text(
                        "A one-Part Performance named like the waveform, playing it in Element 1, \
                     so it shows in Category Search once the file is loaded",
                    );
                self.no_performance = !with;
            });
    }

    fn wave(&mut self, ui: &mut Ui, op: &Arc<Opened>, i: usize, pal: &Palette) {
        let w = &op.waves[i];
        let zones = w.zones();
        if self.zone >= zones.len() {
            self.zone = 0;
        }
        self.name_field(ui, w, i);
        let bank = match w.bank() {
            1 => "User".to_string(),
            b => format!("Library {}", b.saturating_sub(1)),
        };
        ui.label(
            RichText::new(format!(
                "{bank} {} · {} keybank{} in {} zone{}",
                w.number(),
                w.keybanks.len(),
                if w.keybanks.len() == 1 { "" } else { "s" },
                zones.len(),
                if zones.len() == 1 { "" } else { "s" }
            ))
            .color(pal.dim),
        );
        if w.sounds.is_none() {
            ui.label(
                RichText::new("This waveform's sound is damaged or missing in the file.")
                    .color(crate::theme::NEUTRAL),
            );
        }
        let free = !self.busy();
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    free && w.sounds.is_some(),
                    egui::Button::new("Add zones from WAVs…"),
                )
                .clicked()
            {
                self.choose_wavs(Into::Zones(i));
            }
            if ui
                .add_enabled(
                    free && zones.len() > 1,
                    egui::Button::new("Share the keys out"),
                )
                .on_hover_text(
                    "Spreads the zones over the keys by their root notes: each up to halfway to \
                     the next. Zones on the same root split the velocities.",
                )
                .clicked()
            {
                let roots: Vec<u8> = zones
                    .iter()
                    .map(|z| w.keybanks[z.keybanks[0]].root())
                    .collect();
                let mut ks = w.keybanks.clone();
                for (z, (keys, vel)) in zones.iter().zip(ranges(&roots)) {
                    for &k in &z.keybanks {
                        ks[k].set_keys(keys.0, keys.1);
                        ks[k].set_velocities(vel.0, vel.1);
                    }
                }
                self.queue(move |op| {
                    op.file.set_keybanks(i, &ks);
                    Ok(())
                });
            }
            if ui
                .add_enabled(
                    free && w.bank() == 1,
                    egui::Button::new("Make a Performance that plays it"),
                )
                .on_hover_text(
                    "A one-Part Performance named like the waveform, playing it in Element 1",
                )
                .clicked()
            {
                let name = w
                    .name
                    .trim()
                    .trim_end_matches(".wav")
                    .trim_end_matches(".WAV")
                    .to_string();
                let number = w.number();
                self.queue(move |op| {
                    op.file.add_performance(&name, number);
                    Ok(())
                });
                self.message =
                    Some("Added a Performance that plays it; it's under Performances.".into());
            }
            if ui
                .add_enabled(free, egui::Button::new("Remove this waveform…"))
                .clicked()
            {
                self.pending = Some(Pending::RemoveWave(i));
            }
        });
        ui.add_space(8.0);
        let press = keymap(ui, w, &zones, self.zone, pal);
        if let Some(z) = press.picked {
            self.zone = z;
        }
        match press.held {
            Some((key, z)) if self.held != Some((key, z)) => {
                self.zone = z;
                self.held = Some((key, z));
                self.play(op, i, &zones[z], key);
            }
            Some(_) => {}
            None => {
                if self.held.take().is_some() {
                    self.audition.stop();
                }
            }
        }
        ui.add_space(10.0);
        self.zone_table(ui, w, &zones, pal);
        let Some(zone) = zones.get(self.zone).cloned() else {
            return;
        };
        ui.add_space(10.0);
        let k = w.keybanks[zone.keybanks[0]];
        ui.horizontal(|ui| {
            let playing = self.audition.playing();
            if playing {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(100));
            }
            let can_play = self.audition.ready() && w.sounds.is_some() && k.plain();
            let play = ui
                .add_enabled(
                    can_play,
                    egui::Button::new(if playing { "■ Stop" } else { "▶ Play" }),
                )
                .on_hover_text(
                    "Plays this zone at its root key through the plugin's output. Hold a \
                     key on the keymap above to hear any key.",
                )
                .on_disabled_hover_text(if self.audition.ready() {
                    "Its sound can't be read."
                } else {
                    "Heard once the plugin's audio is running in the host."
                });
            if play.clicked() {
                if playing {
                    self.audition.stop();
                } else {
                    self.play(op, i, &zone, k.root());
                }
            }
            ui.label(RichText::new(format!("Zone {}", self.zone + 1)).strong());
            ui.label(
                RichText::new(format!(
                    "{} samples at {} Hz ({:.2} s)",
                    k.length(),
                    k.rate(),
                    k.length() as f32 / k.rate().max(1) as f32,
                ))
                .color(pal.dim),
            );
        });
        ui.add_space(4.0);
        let fresh = matches!(&self.peaks, Some(p) if p.wave == i && p.zone == self.zone);
        if !fresh {
            self.peaks = op
                .sound(i)
                .and_then(|s| peaks(w, s, &zone, 1200))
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
        self.zone_editor(ui, w, i, &zone);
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
            if ui
                .add_enabled(
                    free && zones.len() > 1,
                    egui::Button::new("Remove this zone"),
                )
                .clicked()
            {
                let gone = zone.keybanks.clone();
                let zone_n = self.zone;
                self.queue(move |op| {
                    let w = op.waves.get(i).ok_or("That waveform is gone.")?.clone();
                    let sounds = op
                        .samples(i)
                        .ok_or("This waveform's sound can't be read.")?;
                    let keep = |n: &usize| !gone.contains(n);
                    let keybanks: Vec<Keybank> = (0..w.keybanks.len())
                        .filter(keep)
                        .map(|n| w.keybanks[n])
                        .collect();
                    let sounds: Vec<Vec<i16>> = (0..sounds.len())
                        .filter(keep)
                        .map(|n| sounds[n].clone())
                        .collect();
                    op.file.set_waveform(i, &keybanks, &sounds);
                    Ok(())
                });
                self.zone = zone_n.saturating_sub(1);
                self.peaks = None;
            }
        });
    }

    fn name_field(&mut self, ui: &mut Ui, w: &Waveform, i: usize) {
        let mut text = match &self.naming {
            Some((n, t)) if *n == i => t.clone(),
            _ => w.name.trim().to_string(),
        };
        let r = ui.add(
            egui::TextEdit::singleline(&mut text)
                .font(egui::TextStyle::Heading)
                .char_limit(ysfc::build::NAME_LENGTH.max(w.name.len()))
                .frame(false)
                .desired_width(ui.available_width().min(420.0)),
        );
        let r = r.on_hover_text("The waveform's name; click to change it");
        if r.changed() {
            self.naming = Some((i, text.clone()));
        }
        if r.lost_focus() {
            if let Some((n, t)) = self.naming.take() {
                let t = t.trim().to_string();
                if n == i && !t.is_empty() && t != w.name.trim() {
                    self.queue(move |op| {
                        op.file.rename_waveform(i, &t);
                        Ok(())
                    });
                }
            }
        }
    }

    /// The picked zone's settings. A setting is only written when its
    /// control is moved, so looking changes nothing.
    fn zone_editor(&mut self, ui: &mut Ui, w: &Waveform, i: usize, zone: &Zone) {
        let first = w.keybanks[zone.keybanks[0]];
        let mut k = first;
        let mut moved = false;
        let last = k.length().saturating_sub(1);
        let mut pans: Vec<i8> = zone.keybanks.iter().map(|&n| w.keybanks[n].pan()).collect();
        let mut pan_moved = false;
        egui::Grid::new("edit-zone-editor")
            .num_columns(4)
            .spacing(vec2(12.0, 6.0))
            .show(ui, |ui| {
                let (mut lo, mut hi) = k.keys();
                ui.label("Keys");
                ui.horizontal(|ui| {
                    let a = ui.add(key_drag(&mut lo)).changed();
                    ui.label("to");
                    let b = ui.add(key_drag(&mut hi)).changed();
                    if a || b {
                        k.set_keys(lo.min(hi), hi.max(lo));
                        moved = true;
                    }
                });
                let (mut vlo, mut vhi) = k.velocities();
                ui.label("Velocity");
                ui.horizontal(|ui| {
                    let a = ui
                        .add(egui::DragValue::new(&mut vlo).range(1..=127).speed(0.3))
                        .changed();
                    ui.label("to");
                    let b = ui
                        .add(egui::DragValue::new(&mut vhi).range(1..=127).speed(0.3))
                        .changed();
                    if a || b {
                        k.set_velocities(vlo.min(vhi), vhi.max(vlo));
                        moved = true;
                    }
                });
                ui.end_row();

                let mut root = k.root();
                ui.label("Root");
                if ui
                    .add(key_drag(&mut root))
                    .on_hover_text("The key that plays the sound at its own pitch")
                    .changed()
                {
                    k.set_root(root);
                    moved = true;
                }
                let mut level = k.level_db();
                ui.label("Level");
                if ui
                    .add(
                        egui::Slider::new(&mut level, -95.25..=0.0)
                            .step_by(0.375)
                            .suffix(" dB"),
                    )
                    .changed()
                {
                    k.set_level_db(level);
                    moved = true;
                }
                ui.end_row();

                let mut coarse = k.coarse();
                let mut fine = k.fine();
                ui.label("Tune");
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::DragValue::new(&mut coarse)
                                .range(-64..=63)
                                .speed(0.2)
                                .suffix(" st"),
                        )
                        .changed()
                    {
                        k.set_coarse(coarse);
                        moved = true;
                    }
                    if ui
                        .add(
                            egui::DragValue::new(&mut fine)
                                .range(-64..=63)
                                .speed(0.2)
                                .suffix(" fine"),
                        )
                        .changed()
                    {
                        k.set_fine(fine);
                        moved = true;
                    }
                });
                ui.label(if pans.len() == 2 { "Pan L / R" } else { "Pan" });
                ui.horizontal(|ui| {
                    for p in pans.iter_mut() {
                        pan_moved |= ui
                            .add(
                                egui::DragValue::new(p)
                                    .range(-63..=63)
                                    .speed(0.3)
                                    .custom_formatter(|n, _| pan_text(n as i8)),
                            )
                            .changed();
                    }
                });
                ui.end_row();

                let mut looping = k.looping();
                ui.label("Loop");
                egui::ComboBox::from_id_salt("edit-loop")
                    .selected_text(loop_name(looping))
                    .show_ui(ui, |ui| {
                        for l in [Loop::Off, Loop::Forward, Loop::Backward] {
                            if ui.selectable_value(&mut looping, l, loop_name(l)).changed() {
                                k.set_looping(l);
                                if l != Loop::Off && k.loop_start() > k.end() {
                                    k.set_loop_start(k.start());
                                }
                                moved = true;
                            }
                        }
                    });
                let speed = (last as f64 / 400.0).max(1.0);
                let (mut start, mut loop_start, mut end) = (k.start(), k.loop_start(), k.end());
                ui.label("Start · loop · end");
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::DragValue::new(&mut start)
                                .range(0..=last)
                                .speed(speed),
                        )
                        .on_hover_text("Where it starts playing, in samples")
                        .changed()
                    {
                        k.set_start(start.min(k.end()));
                        moved = true;
                    }
                    if ui
                        .add_enabled(
                            k.looping() != Loop::Off,
                            egui::DragValue::new(&mut loop_start)
                                .range(0..=last)
                                .speed(speed),
                        )
                        .on_hover_text("Where the loop starts")
                        .changed()
                    {
                        k.set_loop_start(loop_start.min(k.end()));
                        moved = true;
                    }
                    if ui
                        .add(egui::DragValue::new(&mut end).range(0..=last).speed(speed))
                        .on_hover_text("The last sample played: the loop's end")
                        .changed()
                    {
                        let floor = if k.looping() == Loop::Off {
                            k.start()
                        } else {
                            k.start().max(k.loop_start())
                        };
                        k.set_end(end.max(floor));
                        moved = true;
                    }
                });
                ui.end_row();
            });
        if !moved && !pan_moved {
            return;
        }
        let mut ks = w.keybanks.clone();
        for (p, &n) in pans.iter().zip(&zone.keybanks) {
            let own = w.keybanks[n];
            let mut kb = if moved { k } else { own };
            // Each keybank keeps its own sound's numbers.
            kb.set_sample_number(own.sample_number());
            kb.set_length(own.length());
            kb.0[11] = own.channels();
            kb.0[5] = own.0[5];
            if pan_moved && *p != own.pan() {
                kb.set_pan(*p);
            }
            ks[n] = kb;
        }
        self.queue(move |op| {
            op.file.set_keybanks(i, &ks);
            Ok(())
        });
    }
    fn choose_folder(&mut self, wave: usize, zone: Option<usize>) {
        self.job = Some(Job::ChooseFolder(
            Self::spawn(|| {
                crate::desktop::choose_folder("Where to save the WAV files")
                    .ok()
                    .flatten()
            }),
            wave,
            zone,
        ));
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
                            ui.label(loop_name(k.looping()));
                            ui.end_row();
                        }
                    });
            });
    }
}

/// A key, shown and typed as a note name (C3 = 60) or a number.
fn key_drag(v: &mut u8) -> egui::DragValue<'_> {
    egui::DragValue::new(v)
        .range(0..=127)
        .speed(0.2)
        .custom_formatter(|n, _| key_name(n as u8))
        .custom_parser(|s| {
            root_from_name(s)
                .map(|n| n as f64)
                .or_else(|| s.parse().ok())
        })
}

fn loop_name(l: Loop) -> &'static str {
    match l {
        Loop::Off => "off",
        Loop::Forward => "forward",
        Loop::Backward => "backward",
        Loop::Other(_) => "?",
    }
}

fn too_many(n: usize) -> String {
    format!(
        "That makes {n} keybanks (one a channel, so two a stereo zone); a waveform holds \
         {MAX_KEYBANKS}."
    )
}

/// The keybanks and samples for WAV files brought in, numbered after the
/// file's own.
fn keybanks_of(file: &File, takes: &[Take]) -> (Vec<Keybank>, Vec<Vec<i16>>) {
    let first = file.next_sample_number();
    let mut keybanks = Vec::new();
    let mut sounds = Vec::new();
    for t in takes {
        keybanks.extend(t.keybanks(first + keybanks.len() as u32));
        sounds.extend(t.sound.channels.iter().cloned());
    }
    (keybanks, sounds)
}

/// A name for a waveform made from these WAVs: their file names' common
/// start, else the first one's name.
fn common_name(takes: &[Take]) -> String {
    let stems: Vec<String> = takes
        .iter()
        .map(|t| {
            t.name
                .rsplit_once('.')
                .map_or(t.name.clone(), |(s, _)| s.to_string())
        })
        .collect();
    let first = stems.first().cloned().unwrap_or_default();
    let common: String = first
        .chars()
        .enumerate()
        .take_while(|(n, c)| stems.iter().all(|s| s.chars().nth(*n) == Some(*c)))
        .map(|(_, c)| c)
        .collect();
    let common = common
        .trim_matches(|c: char| c == ' ' || c == '_' || c == '-')
        .to_string();
    if common.len() >= 3 {
        common
    } else {
        first
    }
}

/// Reads WAV files (off the window's thread: big ones take a moment).
fn read_wavs(paths: &[PathBuf]) -> Result<Vec<Take>, String> {
    let mut takes = Vec::new();
    for p in paths {
        let raw = std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?;
        let sound = Sound::read(&raw).map_err(|e| format!("{}: {e}", p.display()))?;
        if sound.frames() == 0 {
            return Err(format!("{} has no sound in it.", p.display()));
        }
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        takes.push(Take::new(&name, sound));
    }
    takes.sort_by(|a, b| a.root.cmp(&b.root).then_with(|| a.name.cmp(&b.name)));
    Ok(takes)
}

/// Writes the file to `path` (adding the extension if it's missing),
/// checking it reads back first.
fn save(op: &Opened, mut path: PathBuf) -> Result<PathBuf, String> {
    if ext_of(&path) != op.ext {
        let name = format!(
            "{}.{}",
            path.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            op.ext
        );
        path.set_file_name(name);
    }
    let bytes = op.file.write();
    File::read(&bytes).map_err(|e| format!("The file came out wrong, so it wasn't saved: {e}"))?;
    let temp = path.with_extension(format!("{}.part", op.ext));
    std::fs::write(&temp, &bytes).map_err(|e| format!("{}: {e}", temp.display()))?;
    std::fs::rename(&temp, &path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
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
                let title = ysfc::text(&e.title).trim().to_string();
                if kind == Kind::Performance && !title.is_empty() {
                    // A Performance's title is its name; the entry's name
                    // is its first Part's.
                    ui.label(&title);
                    let part = e.label();
                    ui.label(
                        RichText::new(if part == title {
                            String::new()
                        } else {
                            format!("Part 1: {part}")
                        })
                        .color(pal.dim),
                    );
                } else {
                    ui.label(e.label());
                    ui.label(RichText::new(title).color(pal.dim));
                }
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
fn keymap(ui: &mut Ui, w: &Waveform, zones: &[Zone], picked: usize, pal: &Palette) -> KeyPress {
    let width = (ui.available_width() - 14.0).max(256.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 150.0), Sense::click_and_drag());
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
                fill(if pal.dark { 35 } else { 30 }),
                Stroke::new(1.0_f32, fill(160)),
                egui::StrokeKind::Inside,
            );
        }
    }
    if let Some(r) = rects.get(picked) {
        p.rect(
            r.shrink(0.5),
            1.0,
            fill(if pal.dark { 110 } else { 70 }),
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
    let key_at = |at: egui::Pos2| ((at.x - map.min.x) / key_w).clamp(0.0, 127.0) as u8;
    let hover = response.hover_pos();
    if let Some(at) = hover {
        if map.contains(at) {
            let vel = (1.0 + (map.max.y - at.y) / map.height() * 126.0).round() as u8;
            response.clone().on_hover_text(format!(
                "{} · velocity {vel} · hold to hear it",
                key_name(key_at(at))
            ));
        }
    }
    let mut press = KeyPress::default();
    if let Some(at) = response.interact_pointer_pos() {
        if response.clicked() {
            press.picked = rects.iter().rposition(|r| r.contains(at));
        }
        if response.is_pointer_button_down_on() {
            let at = pos2(at.x.clamp(map.min.x, map.max.x - 0.5), at.y);
            press.held = rects
                .iter()
                .rposition(|r| r.contains(at))
                .map(|z| (key_at(at), z));
        }
    }
    press
}

/// What the keymap was asked: a zone picked, and the key held down.
#[derive(Default)]
struct KeyPress {
    picked: Option<usize>,
    held: Option<(u8, usize)>,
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
