//! The plugin's window: a Breeze toolbar with the pages along the top, and
//! the page below it.

use std::sync::{Arc, RwLock};
use std::time::Duration;

use nih_plug_egui::egui::{self, Color32, RichText, Ui};

use crate::lanes_page::LanesPage;
use crate::librarian::Librarian;
use crate::midi_page::MidiPage;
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
    Librarian,
    System,
    Lanes,
    Midi,
    Monitor,
}

impl Page {
    pub const ALL: [Page; 6] = [
        Page::Performance,
        Page::Librarian,
        Page::System,
        Page::Lanes,
        Page::Midi,
        Page::Monitor,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Page::Performance => "Performance",
            Page::Librarian => "Librarian",
            Page::System => "System",
            Page::Lanes => "Lanes",
            Page::Midi => "MIDI",
            Page::Monitor => "Monitor",
        }
    }
}

pub struct Editor {
    /// Light, dark, or `None` to follow the desktop; kept with the project.
    theme: Arc<RwLock<Option<Theme>>>,
    /// The MIDI port picked for the MODX; kept with the project.
    port: Arc<RwLock<Option<String>>>,
    page: Page,
    librarian: Librarian,
    system: SystemPage,
    performance: PerformancePage,
    monitor: MonitorPage,
    midi: MidiPage,
    lanes: LanesPage,
}

impl Editor {
    pub fn new(
        theme: Arc<RwLock<Option<Theme>>>,
        port: Arc<RwLock<Option<String>>>,
        kept: Arc<RwLock<Option<Vec<u8>>>>,
        monitor_settings: Arc<RwLock<Settings>>,
        monitor: Arc<Monitor>,
    ) -> Self {
        Editor {
            port,
            monitor: MonitorPage::new(monitor_settings, monitor),
            midi: MidiPage::default(),
            lanes: LanesPage::default(),
            theme,
            page: Page::Performance,
            librarian: Librarian::default(),
            system: SystemPage::default(),
            performance: PerformancePage::new(kept),
        }
    }

    /// Shows `page`.
    pub fn show_page(&mut self, page: Page) {
        self.page = page;
    }

    /// The Performance page, to open it on a section.
    pub fn performance(&mut self) -> &mut PerformancePage {
        &mut self.performance
    }

    /// The MIDI page, to open a song on it.
    pub fn midi(&mut self) -> &mut MidiPage {
        &mut self.midi
    }

    /// The Librarian page, to open it on a bank or folder.
    pub fn librarian(&mut self) -> &mut Librarian {
        &mut self.librarian
    }

    fn theme(&self) -> Theme {
        self.theme.read().unwrap().unwrap_or_else(Theme::system)
    }

    /// Draws the window for `state`; what its buttons ask for goes to
    /// `send`.
    pub fn ui(&mut self, ctx: &egui::Context, state: &State, send: &mut dyn FnMut(Command)) {
        theme::apply(ctx, self.theme());
        let pal = theme::get(ctx);
        // The MIDI thread and the desktop's theme change on their own;
        // look again regularly.
        ctx.request_repaint_after(Duration::from_millis(250));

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
                Page::Librarian => self.librarian.ui(ui, state, send, &pal),
                Page::System => self.system.ui(ui, state, send, &pal),
                Page::Monitor => self.monitor.ui(ui, &pal),
                Page::Midi => self.midi.ui(ui, state, send, &pal),
                Page::Lanes => self.lanes.ui(ui, state, send, &pal),
            });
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
                self.theme_menu(ui);
                self.settings_menu(ui, state, send, pal);
                ui.add_space(8.0);
                status(ui, state, pal);
            });
        });
        if let Some(m) = &state.message {
            ui.label(RichText::new(m).color(theme::NEUTRAL));
        }
    }

    fn settings_menu(
        &mut self,
        ui: &mut Ui,
        state: &State,
        send: &mut dyn FnMut(Command),
        pal: &Palette,
    ) {
        ui.menu_button("Settings", |ui| {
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
            ui.label(
                RichText::new(format!(
                    "Files are kept in {}.",
                    crate::library::short(&state.folders.root)
                ))
                .color(pal.dim),
            );
        });
    }

    fn theme_menu(&mut self, ui: &mut Ui) {
        let current = *self.theme.read().unwrap();
        let label = match current {
            None => "Theme: Desktop",
            Some(Theme::Light) => "Theme: Light",
            Some(Theme::Dark) => "Theme: Dark",
        };
        ui.menu_button(label, |ui| {
            for (choice, name) in [
                (None, "Follow the desktop"),
                (Some(Theme::Light), "Light"),
                (Some(Theme::Dark), "Dark"),
            ] {
                if ui.radio(current == choice, name).clicked() {
                    *self.theme.write().unwrap() = choice;
                    ui.close_menu();
                }
            }
        });
    }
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
