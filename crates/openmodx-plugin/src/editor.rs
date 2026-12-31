//! The plugin's window: a Breeze toolbar with the pages along the top, and
//! the page below it.

use std::sync::{Arc, RwLock};
use std::time::Duration;

use nih_plug_egui::egui::{self, Color32, RichText, Ui};

use crate::lanes::Lanes;
use crate::lanes_view::LanesView;
use crate::librarian::Librarian;
use crate::modx::{Command, State};
use crate::monitor::{Monitor, Settings};
use crate::monitor_page::MonitorPage;
use crate::performance_page::PerformancePage;
use crate::system_page::SystemPage;
use crate::theme::{self, Palette, Theme};

/// The window's pages, in the order of their tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Performance,
    LiveSets,
    Editor,
    Librarian,
    Utility,
}

impl Page {
    pub const ALL: [Page; 5] = [
        Page::Performance,
        Page::LiveSets,
        Page::Editor,
        Page::Librarian,
        Page::Utility,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Page::Performance => "Performance",
            Page::LiveSets => "Live Sets",
            Page::Editor => "Editor",
            Page::Librarian => "Librarian",
            Page::Utility => "Utility",
        }
    }
}

pub struct Editor {
    /// Light, dark, or `None` to follow the desktop; kept with the project.
    theme: Arc<RwLock<Option<Theme>>>,
    /// The accent colour, kept for every project.
    look: theme::Look,
    /// The MIDI port picked for the MODX; kept with the project.
    port: Arc<RwLock<Option<String>>>,
    page: Page,
    librarian: Librarian,
    system: SystemPage,
    live_sets: crate::live_sets_page::LiveSetsPage,
    edit: crate::edit_page::EditPage,
    performance: PerformancePage,
    monitor: MonitorPage,
    /// Whether the Monitor dialog is open.
    monitor_open: bool,
    midi_in: crate::midi_in_page::MidiInPage,
    /// Whether the MIDI In dialog is open.
    midi_in_open: bool,
    backup: crate::backup_page::BackupPage,
    backup_open: bool,
    sampler: crate::sampler_page::SamplerPage,
    sampler_open: bool,
    lanes: LanesView,
    /// A folder chooser asked for, for the project's takes.
    choosing: Option<std::sync::mpsc::Receiver<Option<std::path::PathBuf>>>,
    /// The part of the menu opened, by its name: parts open on a click,
    /// not on hovering.
    menu_open: Option<&'static str>,
}

impl Editor {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        theme: Arc<RwLock<Option<Theme>>>,
        port: Arc<RwLock<Option<String>>>,
        kept: Arc<RwLock<Option<Vec<u8>>>>,
        monitor_settings: Arc<RwLock<Settings>>,
        monitor: Arc<Monitor>,
        lanes: Arc<Lanes>,
        audition: Arc<crate::audition::Audition>,
        midi_in: (Arc<RwLock<crate::thru::Routing>>, Arc<crate::thru::Status>),
    ) -> Self {
        Editor {
            midi_in: crate::midi_in_page::MidiInPage::new(midi_in.0, midi_in.1),
            midi_in_open: false,
            backup: Default::default(),
            backup_open: false,
            sampler: Default::default(),
            sampler_open: false,
            port,
            monitor: MonitorPage::new(monitor_settings, monitor),
            monitor_open: false,
            lanes: LanesView::new(lanes),
            choosing: None,
            menu_open: None,
            theme,
            look: theme::Look::load(),
            page: Page::Performance,
            librarian: Librarian::default(),
            system: SystemPage::default(),
            live_sets: Default::default(),
            edit: crate::edit_page::EditPage::new(audition),
            performance: PerformancePage::new(kept),
        }
    }

    /// Shows `page`.
    pub fn show_page(&mut self, page: Page) {
        self.page = page;
    }

    /// Shows the Editor page with a library file opening in it.
    pub fn open_file(&mut self, path: std::path::PathBuf) {
        self.page = Page::Editor;
        self.edit.open(path);
    }

    /// Opens the MIDI In dialog.
    pub fn show_midi_in(&mut self) {
        self.midi_in_open = true;
    }

    /// Opens the Monitor dialog.
    pub fn show_monitor(&mut self) {
        self.monitor_open = true;
    }

    /// The Performance page, to open it on a section.
    pub fn performance(&mut self) -> &mut PerformancePage {
        &mut self.performance
    }

    /// The lanes under the Librarian.
    pub fn lanes(&mut self) -> &mut LanesView {
        &mut self.lanes
    }

    /// The Librarian page: the takes.
    pub fn librarian(&mut self) -> &mut Librarian {
        &mut self.librarian
    }

    fn theme(&self) -> Theme {
        self.theme.read().unwrap().unwrap_or_else(Theme::system)
    }

    /// Draws the window for `state`; what its buttons ask for goes to
    /// `send`.
    pub fn ui(&mut self, ctx: &egui::Context, state: &State, send: &mut dyn FnMut(Command)) {
        theme::apply(ctx, self.theme().palette_with(&self.look));
        let pal = theme::get(ctx);
        // The MIDI thread and the desktop's theme change on their own;
        // look again regularly.
        ctx.request_repaint_after(Duration::from_millis(250));
        // The MIDI thread asks the MODX what it plays while this is open.
        *state.seen.lock().unwrap() = Some(std::time::Instant::now());

        egui::TopBottomPanel::top("toolbar")
            .frame(
                egui::Frame::NONE
                    .fill(pal.header)
                    .inner_margin(egui::Margin::symmetric(10, 6)),
            )
            .show(ctx, |ui| self.toolbar(ui, state, send, &pal));

        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(pal.window)
                    .inner_margin(egui::Margin::same(14)),
            )
            .show(ctx, |ui| match self.page {
                Page::Performance => self.performance.ui(ui, state, send, &pal),
                Page::LiveSets => self.live_sets.ui(ui, state, send, &pal),
                Page::Editor => self.edit.ui(ui, state, send, &pal),
                Page::Librarian => self.librarian.ui(ui, state, send, &pal, &mut self.lanes),
                Page::Utility => self.system.ui(ui, state, send, &pal),
            });

        if self.monitor_open {
            let mut open = true;
            egui::Window::new("Monitor")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .default_width(560.0)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(ctx, |ui| self.monitor.ui(ui, &pal));
            self.monitor_open = open;
        }

        if self.sampler_open {
            let mut open = true;
            egui::Window::new("Sampler")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .default_width(560.0)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(ctx, |ui| self.sampler.ui(ui, state, send, &pal));
            if !open {
                self.sampler.close();
            }
            self.sampler_open = open;
        }

        if self.backup_open {
            let mut open = true;
            egui::Window::new("Back up and restore")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .default_width(620.0)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(ctx, |ui| self.backup.ui(ui, state, send, &pal));
            self.backup_open = open;
        }

        if self.midi_in_open {
            let mut open = true;
            egui::Window::new("MIDI In")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .default_width(860.0)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(ctx, |ui| self.midi_in.ui(ui, &pal, &state.folders.root));
            self.midi_in_open = open;
        }
    }

    fn toolbar(
        &mut self,
        ui: &mut Ui,
        state: &State,
        send: &mut dyn FnMut(Command),
        pal: &Palette,
    ) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("OpenMODX").size(17.0).color(pal.text));
            ui.add_space(12.0);
            for page in Page::ALL {
                if tab(ui, page.name(), self.page == page, pal).clicked() {
                    self.page = page;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.main_menu(ui, state, send, pal);
                ui.add_space(8.0);
                status(ui, state, pal);
            });
        });
        if let Some(m) = &state.message {
            ui.label(RichText::new(m).color(theme::NEUTRAL));
        }
    }

    /// The hamburger menu, as in KDE's apps: what isn't a page.
    fn main_menu(
        &mut self,
        ui: &mut Ui,
        state: &State,
        send: &mut dyn FnMut(Command),
        pal: &Palette,
    ) {
        let button = egui::Button::new("    ").min_size(egui::vec2(30.0, 26.0));
        let r = egui::menu::menu_custom_button(ui, button, |ui| {
            ui.set_min_width(230.0);
            let monitoring = self.monitor.is_on();
            if ui
                .add(egui::Button::new("Monitor…").shortcut_text(if monitoring {
                    "on"
                } else {
                    ""
                }))
                .on_hover_text("Hear the MODX straight from its USB audio")
                .clicked()
            {
                self.monitor_open = true;
                ui.close_menu();
            }
            if ui
                .add(
                    egui::Button::new("MIDI In…").shortcut_text(if self.midi_in.is_on() {
                        "on"
                    } else {
                        ""
                    }),
                )
                .on_hover_text("Play the MODX from a controller or MIDI on this track")
                .clicked()
            {
                self.midi_in_open = true;
                ui.close_menu();
            }
            if ui
                .button("Sampler…")
                .on_hover_text("Record a synth note by note into an SFZ instrument and a MODX file")
                .clicked()
            {
                self.sampler_open = true;
                ui.close_menu();
            }
            if ui
                .button("Back up and restore…")
                .on_hover_text(
                    "Save the MODX's User banks to files, put a backup back, or import files",
                )
                .clicked()
            {
                self.backup_open = true;
                ui.close_menu();
            }
            self.project_menu(ui, state, pal);
            ui.separator();
            self.port_menu(ui, state, send, pal);
            self.theme_menu(ui);
            ui.separator();
            if ui.button("Open the OpenMODX folder").clicked() {
                let root = &state.folders.root;
                let _ = std::fs::create_dir_all(root);
                let _ = std::process::Command::new("xdg-open").arg(root).spawn();
                ui.close_menu();
            }
            if fold(ui, &mut self.menu_open, "About OpenMODX") {
                ui.indent("about", |ui| {
                    ui.label(
                        RichText::new(format!("OpenMODX {}", env!("CARGO_PKG_VERSION"))).strong(),
                    );
                    ui.label(
                        RichText::new("Edit and keep the Yamaha MODX's Performances.")
                            .color(pal.dim),
                    );
                    ui.label(RichText::new("GPL-3.0-or-later").color(pal.dim));
                });
            }
        });
        // The menu opens with its parts closed.
        if r.response.clicked() {
            self.menu_open = None;
        }
        // Three lines, as Breeze draws the menu icon.
        let r = r.response.on_hover_text("Menu");
        let c = r.rect.center();
        let color = if r.hovered() { pal.text } else { pal.dim };
        for dy in [-5.0, 0.0, 5.0] {
            ui.painter().line_segment(
                [
                    egui::pos2(c.x - 7.0, c.y + dy),
                    egui::pos2(c.x + 7.0, c.y + dy),
                ],
                egui::Stroke::new(1.5_f32, color),
            );
        }
    }

    /// The project's name and where its takes are kept.
    fn project_menu(&mut self, ui: &mut Ui, state: &State, pal: &Palette) {
        if let Some(rx) = &self.choosing {
            if let Ok(chosen) = rx.try_recv() {
                self.choosing = None;
                if let Some(dir) = chosen {
                    self.lanes.lanes().edit(|a| a.folder = Some(dir));
                }
            }
        }
        if !fold(ui, &mut self.menu_open, "Project") {
            return;
        }
        ui.indent("project", |ui| {
            let lanes = self.lanes.lanes().clone();
            let mut arr = lanes.arrangement();
            ui.label(RichText::new("The project's name").strong());
            let mut name = arr.project.clone();
            if ui
                .add(egui::TextEdit::singleline(&mut name).hint_text("Named at the first take"))
                .changed()
            {
                lanes.edit(|a| a.project = name.clone());
            }
            ui.add_space(4.0);
            ui.label(RichText::new("Its takes are kept in").strong());
            let dir = arr.dir(&state.folders);
            ui.label(RichText::new(crate::library::short(&dir)).color(pal.dim));
            ui.label(
                RichText::new(format!(
                    "and every take is copied to {} for other projects.",
                    crate::library::short(&state.folders.midi())
                ))
                .color(pal.dim),
            );
            if ui
                .add_enabled(self.choosing.is_none(), egui::Button::new("Keep them in the DAW project's folder…"))
                .on_hover_text("Choose the folder the DAW project is saved in; the takes go in an OpenMODX MIDI folder there")
                .clicked()
            {
                let (tx, rx) = std::sync::mpsc::channel();
                self.choosing = Some(rx);
                let _ = std::thread::Builder::new()
                    .name("openmodx-choose".into())
                    .spawn(move || {
                        let chosen = crate::desktop::choose_folder("The DAW project's folder");
                        let _ = tx.send(chosen.ok().flatten());
                    });
                ui.close_menu();
            }
            if arr.folder.is_some()
                && ui
                    .button("Keep them in the OpenMODX folder")
                    .clicked()
            {
                lanes.edit(|a| a.folder = None);
            }
        });
    }

    fn port_menu(
        &mut self,
        ui: &mut Ui,
        state: &State,
        send: &mut dyn FnMut(Command),
        pal: &Palette,
    ) {
        if !fold(ui, &mut self.menu_open, "MIDI port") {
            return;
        }
        ui.indent("port", |ui| {
            ui.label(RichText::new("The MODX's MIDI port").strong());
            let current = self.port.read().unwrap().clone();
            let mut choice = current.clone();
            ui.radio_value(&mut choice, None, "Find the MODX by itself");
            let mut ports = state.ports.clone();
            if let Some(c) = &current {
                if !ports.contains(c) {
                    ports.push(c.clone());
                }
            }
            for p in ports {
                ui.radio_value(&mut choice, Some(p.clone()), p);
            }
            if choice != current {
                *self.port.write().unwrap() = choice.clone();
                send(Command::UsePort(choice));
                ui.close_menu();
            }
            ui.separator();
            ui.label(
                RichText::new(
                    "Device number 1 and MIDI channel 1 are used, as the MODX comes set.",
                )
                .color(pal.dim),
            );
        });
    }

    fn theme_menu(&mut self, ui: &mut Ui) {
        let current = *self.theme.read().unwrap();
        if !fold(ui, &mut self.menu_open, "Theme") {
            return;
        }
        ui.indent("theme", |ui| {
            for (choice, name) in [
                (None, "Follow the desktop"),
                (Some(Theme::Light), "Breeze Light"),
                (Some(Theme::Dark), "Breeze Dark"),
            ] {
                if ui.radio(current == choice, name).clicked() {
                    *self.theme.write().unwrap() = choice;
                    ui.close_menu();
                }
            }
            ui.separator();
            ui.label("Accent colour");
            let before = self.look.clone();
            let desktop = theme::desktop_accent();
            ui.horizontal_wrapped(|ui| {
                ui.set_max_width(260.0);
                if theme::swatch(
                    ui,
                    desktop,
                    self.look.accent == theme::Accent::Desktop,
                    "The desktop's accent colour (Colours in System Settings, from the wallpaper too)",
                )
                .clicked()
                {
                    self.look.accent = theme::Accent::Desktop;
                }
                for (name, c) in theme::ACCENTS {
                    let on = self.look.accent == theme::Accent::Color(c);
                    if theme::swatch(ui, theme::rgb(c), on, name).clicked() {
                        self.look.accent = theme::Accent::Color(c);
                    }
                }
                let [r, g, b, _] = self.look.accent_color().to_array();
                let mut c = [r, g, b];
                if egui::color_picker::color_edit_button_srgb(ui, &mut c)
                    .on_hover_text("Any colour")
                    .changed()
                {
                    self.look.accent = theme::Accent::Color(c);
                }
            });
            let mut own = self.look.own.is_some();
            ui.horizontal(|ui| {
                if ui
                    .checkbox(&mut own, "Audio takes in a colour of their own")
                    .on_hover_text("Off, audio takes on the lanes are in their lane's colour")
                    .changed()
                {
                    self.look.own = own.then_some(theme::OWN_DEFAULT);
                }
                if let Some(c) = &mut self.look.own {
                    egui::color_picker::color_edit_button_srgb(ui, c);
                }
            });
            ui.label(
                RichText::new("Each lane's colour is changed from the square in its header.")
                    .small()
                    .color(theme::get(ui.ctx()).dim),
            );
            if self.look != before {
                self.look.save();
            }
        });
    }
}

/// A part of the menu that opens in place when clicked, with an arrow
/// showing whether it's open. Returns whether it's open.
fn fold(ui: &mut Ui, open: &mut Option<&'static str>, name: &'static str) -> bool {
    let is = *open == Some(name);
    let r = ui.add(
        egui::Button::new(name)
            .frame(false)
            .min_size(egui::vec2(ui.available_width(), 22.0)),
    );
    if r.clicked() {
        *open = if is { None } else { Some(name) };
    }
    let is = *open == Some(name);
    let c = egui::pos2(r.rect.right() - 10.0, r.rect.center().y);
    let color = ui.visuals().widgets.inactive.fg_stroke.color;
    let points = if is {
        vec![
            egui::pos2(c.x - 4.0, c.y - 2.0),
            egui::pos2(c.x + 4.0, c.y - 2.0),
            egui::pos2(c.x, c.y + 3.0),
        ]
    } else {
        vec![
            egui::pos2(c.x - 2.0, c.y - 4.0),
            egui::pos2(c.x + 3.0, c.y),
            egui::pos2(c.x - 2.0, c.y + 4.0),
        ]
    };
    ui.painter().add(egui::Shape::convex_polygon(
        points,
        color,
        egui::Stroke::NONE,
    ));
    is
}

/// A page tab: text, with the highlight colour and an underline when it's
/// the page shown.
fn tab(ui: &mut Ui, text: &str, selected: bool, pal: &Palette) -> egui::Response {
    let color = if selected { pal.text } else { pal.dim };
    let r = ui.add(
        egui::Label::new(RichText::new(text).color(color))
            .sense(egui::Sense::click())
            .selectable(false),
    );
    let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
    if selected || r.hovered() {
        let line = if selected { pal.accent } else { pal.line };
        let y = r.rect.bottom() + 3.0;
        ui.painter().line_segment(
            [egui::pos2(r.rect.left(), y), egui::pos2(r.rect.right(), y)],
            egui::Stroke::new(2.0_f32, line),
        );
    }
    ui.add_space(6.0);
    r
}

/// Whether the MODX is connected, as a coloured dot and a line of text.
fn status(ui: &mut Ui, state: &State, pal: &Palette) {
    match (&state.port, state.version) {
        (Some(port), Some(v)) => {
            ui.label(RichText::new("MODX connected").color(pal.dim))
                .on_hover_text(format!(
                    "{port}, firmware {:02X} {:02X} {:02X} {:02X}",
                    v[0], v[1], v[2], v[3]
                ));
            dot(ui, theme::POSITIVE);
        }
        _ => {
            ui.label(RichText::new("MODX not connected").color(pal.dim));
            dot(ui, pal.dim);
        }
    }
}

/// A small filled circle.
fn dot(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 5.0, color);
}
