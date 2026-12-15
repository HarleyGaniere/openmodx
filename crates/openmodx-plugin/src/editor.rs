//! The plugin's window: a Breeze toolbar with the pages along the top, and
//! the page below it.

use std::sync::{Arc, RwLock};
use std::time::Duration;

use nih_plug_egui::egui::{self, Color32, RichText, Ui};

use crate::librarian::Librarian;
use crate::modx::{Command, State};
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

    /// What a page that isn't built yet will hold.
    fn coming(self) -> &'static str {
        match self {
            Page::Performance => "",
            Page::Librarian => {
                "Performances in the Preset, User and Library banks, and Performance and MIDI \
                 files on disk: browse, search, choose, load, save and store."
            }
            Page::System => "Every system setting of the MODX, read from it and changed in place.",
            Page::Lanes => "Audio takes on lanes against the DAW's tempo, to drag onto its tracks.",
            Page::Midi => {
                "Open, record and edit MIDI files, and render them through the MODX onto the lanes."
            }
            Page::Monitor => {
                "Hear the MODX directly through JACK or PipeWire, instead of through the DAW."
            }
        }
    }
}

pub struct Editor {
    /// Light, dark, or `None` to follow the desktop; kept with the project.
    theme: Arc<RwLock<Option<Theme>>>,
    page: Page,
    librarian: Librarian,
    system: SystemPage,
}

impl Editor {
    pub fn new(theme: Arc<RwLock<Option<Theme>>>) -> Self {
        Editor {
            theme,
            page: Page::Performance,
            librarian: Librarian::default(),
            system: SystemPage::default(),
        }
    }

    /// Shows `page`.
    pub fn show_page(&mut self, page: Page) {
        self.page = page;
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
            .show(ctx, |ui| self.toolbar(ui, state, &pal));

        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(pal.window)
                    .inner_margin(egui::Margin::same(14)),
            )
            .show(ctx, |ui| match self.page {
                Page::Performance => performance(ui, state, send, &pal),
                Page::Librarian => self.librarian.ui(ui, state, send, &pal),
                Page::System => self.system.ui(ui, state, send, &pal),
                page => coming(ui, page, &pal),
            });
    }

    fn toolbar(&mut self, ui: &mut Ui, state: &State, pal: &Palette) {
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
                ui.add_space(8.0);
                status(ui, state, pal);
            });
        });
        if let Some(m) = &state.message {
            ui.label(RichText::new(m).color(theme::NEUTRAL));
        }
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
        (Some(_), Some(v)) => {
            ui.label(
                RichText::new(format!(
                    "MODX connected · firmware {:02X} {:02X} {:02X} {:02X}",
                    v[0], v[1], v[2], v[3]
                ))
                .color(pal.dim),
            );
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

fn performance(ui: &mut Ui, state: &State, send: &mut dyn FnMut(Command), pal: &Palette) {
    ui.horizontal(|ui| {
        let can = state.port.is_some() && !state.busy;
        if ui
            .add_enabled(can, egui::Button::new("Read Performance"))
            .clicked()
        {
            send(Command::Refresh);
        }
        if state.busy {
            ui.spinner();
        }
    });
    ui.add_space(10.0);

    let Some(p) = &state.performance else {
        ui.label(RichText::new("No Performance read yet.").color(pal.dim));
        return;
    };
    ui.label(RichText::new(&p.name).size(26.0).color(pal.text));
    ui.add_space(10.0);

    // The Parts as a Breeze list: a view-coloured box with alternate rows.
    egui::Frame::NONE
        .fill(pal.view)
        .stroke(egui::Stroke::new(1.0_f32, pal.line))
        .corner_radius(3.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let row = |ui: &mut Ui, fill: Color32, cells: [RichText; 3]| {
                egui::Frame::NONE
                    .fill(fill)
                    .inner_margin(egui::Margin::symmetric(10, 5))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let [a, b, c] = cells;
                            for (text, width) in [(a, 48.0), (b, 220.0)] {
                                ui.allocate_ui_with_layout(
                                    egui::vec2(width, 18.0),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        ui.set_min_width(width);
                                        ui.label(text);
                                    },
                                );
                            }
                            ui.label(c);
                        });
                    });
            };
            row(
                ui,
                pal.header,
                [
                    RichText::new("Part").strong(),
                    RichText::new("Name").strong(),
                    RichText::new("Category").strong(),
                ],
            );
            for (i, part) in p.parts.iter().enumerate() {
                let fill = if i % 2 == 1 { pal.alternate } else { pal.view };
                row(
                    ui,
                    fill,
                    [
                        RichText::new(part.number.to_string()).color(pal.dim),
                        RichText::new(&part.name),
                        RichText::new(&part.category).color(pal.dim),
                    ],
                );
            }
        });
}

/// A page that isn't built yet, saying what it will hold.
fn coming(ui: &mut Ui, page: Page, pal: &Palette) {
    ui.label(RichText::new(page.name()).size(22.0).color(pal.text));
    ui.add_space(6.0);
    ui.label(RichText::new(page.coming()).color(pal.dim));
    ui.add_space(4.0);
    ui.label(RichText::new("Not built yet.").italics().color(pal.dim));
}
