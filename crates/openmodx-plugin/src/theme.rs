//! KDE Breeze look, light and dark, using Breeze's colour schemes and
//! Noto Sans when the system has it.
//!
//! The palette for the current frame is kept in the egui context, so any
//! drawing code with a `Ui` or `Painter` can get it with [`get`].

use nih_plug_egui::egui::{
    self, Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Id,
    Stroke, TextStyle, Visuals,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Theme {
    Light,
    Dark,
}

/// Colours the editor draws with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub dark: bool,
    /// Toolbars along the top and bottom (Breeze "Header").
    pub header: Color32,
    /// Window background: frames, ruler, lane headers.
    pub window: Color32,
    /// Content areas: lists and lanes (Breeze "View").
    pub view: Color32,
    /// Every other row in lists.
    pub alternate: Color32,
    pub button: Color32,
    pub line: Color32,
    pub grid: Color32,
    pub text: Color32,
    pub dim: Color32,
    /// Breeze highlight blue: selection, focus, active tab.
    pub accent: Color32,
    /// Text on the highlight colour.
    pub on_accent: Color32,
    /// Hovered rows.
    pub hover: Color32,
    pub playhead: Color32,
    pub cursor: Color32,
}

const HIGHLIGHT: Color32 = Color32::from_rgb(61, 174, 233);
/// Breeze's "positive" green.
pub const POSITIVE: Color32 = Color32::from_rgb(39, 174, 96);
/// Breeze's "neutral" orange.
pub const NEUTRAL: Color32 = Color32::from_rgb(246, 116, 0);

impl Theme {
    pub fn toggled(self) -> Self {
        match self {
            Theme::Light => Theme::Dark,
            Theme::Dark => Theme::Light,
        }
    }

    /// What the desktop prefers (see [`crate::desktop`]); dark when it
    /// has no preference or can't be asked.
    pub fn system() -> Self {
        crate::desktop::preference().unwrap_or(Theme::Dark)
    }

    pub fn palette(self) -> Palette {
        match self {
            Theme::Light => Palette {
                dark: false,
                header: Color32::from_rgb(222, 224, 226),
                window: Color32::from_rgb(239, 240, 241),
                view: Color32::from_rgb(255, 255, 255),
                alternate: Color32::from_rgb(247, 247, 247),
                button: Color32::from_rgb(252, 252, 252),
                line: Color32::from_rgb(196, 199, 202),
                grid: Color32::from_rgb(232, 233, 235),
                text: Color32::from_rgb(35, 38, 41),
                dim: Color32::from_rgb(112, 125, 138),
                accent: HIGHLIGHT,
                on_accent: Color32::WHITE,
                hover: Color32::from_rgb(222, 239, 249),
                playhead: NEUTRAL,
                cursor: Color32::from_rgb(41, 128, 185),
            },
            Theme::Dark => Palette {
                dark: true,
                header: Color32::from_rgb(42, 46, 50),
                window: Color32::from_rgb(32, 35, 38),
                view: Color32::from_rgb(20, 22, 24),
                alternate: Color32::from_rgb(29, 31, 34),
                button: Color32::from_rgb(41, 44, 48),
                line: Color32::from_rgb(64, 69, 74),
                grid: Color32::from_rgb(36, 39, 43),
                text: Color32::from_rgb(252, 252, 252),
                dim: Color32::from_rgb(161, 169, 177),
                accent: HIGHLIGHT,
                on_accent: Color32::WHITE,
                hover: Color32::from_rgb(30, 52, 66),
                playhead: NEUTRAL,
                cursor: Color32::from_rgb(93, 190, 240),
            },
        }
    }
}

impl Palette {
    /// Mixes `a` towards `b` by `t` (0 = a, 1 = b).
    pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
        let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
        Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
    }

    /// A block's fill for a part colour.
    pub fn block_fill(&self, part: Color32) -> Color32 {
        Self::mix(part, self.view, if self.dark { 0.55 } else { 0.78 })
    }

    /// A waveform drawn over a block of that part colour.
    pub fn wave(&self, part: Color32) -> Color32 {
        if self.dark {
            Self::mix(part, Color32::WHITE, 0.35)
        } else {
            Self::mix(part, Color32::BLACK, 0.15)
        }
    }

    /// Text in a part colour, readable on the view background.
    pub fn part_text(&self, part: Color32) -> Color32 {
        if self.dark {
            Self::mix(part, Color32::WHITE, 0.3)
        } else {
            Self::mix(part, Color32::BLACK, 0.2)
        }
    }
}

fn id() -> Id {
    Id::new("openmodx-palette")
}

/// The palette set for this frame.
pub fn get(ctx: &Context) -> Palette {
    ctx.data(|d| d.get_temp(id()))
        .unwrap_or_else(|| Theme::Dark.palette())
}

/// Sets the palette and egui's widget look for this frame.
pub fn apply(ctx: &Context, theme: Theme) {
    let pal = theme.palette();
    if ctx.data(|d| d.get_temp::<Palette>(id())) == Some(pal) {
        return;
    }
    ctx.data_mut(|d| d.insert_temp(id(), pal));

    let mut v = if pal.dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    let r = CornerRadius::same(3);
    v.panel_fill = pal.window;
    v.window_fill = pal.window;
    v.window_stroke = Stroke::new(1.0_f32, pal.line);
    v.extreme_bg_color = pal.view;
    v.faint_bg_color = pal.alternate;
    v.code_bg_color = pal.view;
    v.hyperlink_color = pal.accent;
    v.override_text_color = Some(pal.text);
    v.selection.bg_fill = pal.accent;
    v.selection.stroke = Stroke::new(1.0_f32, pal.on_accent);
    v.text_cursor.stroke = Stroke::new(1.5_f32, pal.text);
    v.window_corner_radius = CornerRadius::same(5);
    v.menu_corner_radius = CornerRadius::same(5);

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = pal.window;
    w.noninteractive.weak_bg_fill = pal.window;
    w.noninteractive.bg_stroke = Stroke::new(1.0_f32, pal.line);
    w.noninteractive.fg_stroke = Stroke::new(1.0_f32, pal.text);
    w.noninteractive.corner_radius = r;

    w.inactive.bg_fill = pal.view;
    w.inactive.weak_bg_fill = pal.button;
    w.inactive.bg_stroke = Stroke::new(1.0_f32, pal.line);
    w.inactive.fg_stroke = Stroke::new(1.0_f32, pal.text);
    w.inactive.corner_radius = r;

    // Breeze shows hover as a highlight-coloured outline.
    w.hovered.bg_fill = pal.view;
    w.hovered.weak_bg_fill = pal.button;
    w.hovered.bg_stroke = Stroke::new(1.0_f32, pal.accent);
    w.hovered.fg_stroke = Stroke::new(1.0_f32, pal.text);
    w.hovered.corner_radius = r;
    w.hovered.expansion = 0.0;

    w.active.bg_fill = Palette::mix(pal.button, pal.accent, 0.3);
    w.active.weak_bg_fill = Palette::mix(pal.button, pal.accent, 0.3);
    w.active.bg_stroke = Stroke::new(1.0_f32, pal.accent);
    w.active.fg_stroke = Stroke::new(1.0_f32, pal.text);
    w.active.corner_radius = r;
    w.active.expansion = 0.0;

    w.open = w.hovered;
    ctx.set_visuals(v);
}

/// Noto Sans (Plasma's font) when one of the usual places has it, and
/// Plasma-like text sizes. Called once when the window opens.
pub fn load_fonts(ctx: &Context) {
    const PLACES: &[&str] = &[
        "/usr/share/fonts/google-noto-vf/NotoSans[wght].ttf",
        "/usr/share/fonts/google-noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        "/run/host/fonts/google-noto-vf/NotoSans[wght].ttf",
    ];
    if let Some(bytes) = PLACES.iter().find_map(|p| std::fs::read(p).ok()) {
        let mut fonts = FontDefinitions::default();
        fonts
            .font_data
            .insert("noto-sans".into(), FontData::from_owned(bytes).into());
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, "noto-sans".into());
        ctx.set_fonts(fonts);
    }
    ctx.style_mut(|s| {
        s.text_styles = [
            (TextStyle::Small, FontId::proportional(11.0)),
            (TextStyle::Body, FontId::proportional(13.5)),
            (TextStyle::Button, FontId::proportional(13.5)),
            (TextStyle::Heading, FontId::proportional(18.0)),
            (TextStyle::Monospace, FontId::monospace(13.0)),
        ]
        .into();
        s.spacing.button_padding = egui::vec2(8.0, 3.0);
        s.spacing.interact_size.y = 24.0;
    });
}
