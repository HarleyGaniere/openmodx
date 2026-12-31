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
    /// A colour of their own for one kind of take (wet takes, audio
    /// takes), when it's asked for.
    pub own: Option<Color32>,
}

/// The accent colour and the takes' own colour; saved with the project.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub accent: Accent,
    /// A colour of their own for one kind of take; not offered in
    /// OpenMODX yet, where the lanes hold MIDI takes only.
    pub own: Option<[u8; 3]>,
    /// Colours chosen in place of the usual ones, by name (a part, a
    /// lane).
    pub colors: std::collections::BTreeMap<String, [u8; 3]>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Accent {
    /// The desktop's accent colour, as Plasma keeps it (from the
    /// wallpaper too).
    #[default]
    Desktop,
    Color([u8; 3]),
}

/// Plasma's accent colours, as its Colors page offers them.
pub const ACCENTS: [(&str, [u8; 3]); 10] = [
    ("Magenta", [0xE9, 0x3A, 0x9A]),
    ("Red", [0xE9, 0x3D, 0x58]),
    ("Orange", [0xE9, 0x64, 0x3A]),
    ("Yellow", [0xE8, 0xCB, 0x2D]),
    ("Green", [0x3D, 0xD4, 0x25]),
    ("Teal", [0x00, 0xD3, 0xB8]),
    ("Blue", [0x3D, 0xAE, 0xE9]),
    ("Purple", [0xB8, 0x75, 0xDC]),
    ("Violet", [0x92, 0x6E, 0xE4]),
    ("Gray", [0x68, 0x6B, 0x6F]),
];

/// The default for the takes' own colour: Plasma's magenta.
pub const OWN_DEFAULT: [u8; 3] = [0xE9, 0x3A, 0x9A];

pub fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// The desktop's accent colour from KDE's settings (`kdeglobals`:
/// `AccentColor`, else the selection colour), looked at every few
/// seconds so a change on the desktop shows; Breeze blue without one.
pub fn desktop_accent() -> Color32 {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    static SEEN: Mutex<Option<(Instant, Color32)>> = Mutex::new(None);
    let mut seen = SEEN.lock().unwrap();
    if let Some((at, c)) = *seen {
        if at.elapsed() < Duration::from_secs(3) {
            return c;
        }
    }
    let c = read_kdeglobals().unwrap_or(HIGHLIGHT);
    *seen = Some((Instant::now(), c));
    c
}

fn read_kdeglobals() -> Option<Color32> {
    let dir = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config"))
        })?;
    let text = std::fs::read_to_string(dir.join("kdeglobals")).ok()?;
    kde_accent(&text)
}

/// The accent in a `kdeglobals` file's text.
pub fn kde_accent(text: &str) -> Option<Color32> {
    let mut group = "";
    let (mut accent, mut selection) = (None, None);
    let parse = |v: &str| -> Option<Color32> {
        let n: Vec<u8> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
        (n.len() >= 3).then(|| Color32::from_rgb(n[0], n[1], n[2]))
    };
    for line in text.lines().map(str::trim) {
        if let Some(g) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            group = g;
        } else if let Some((k, v)) = line.split_once('=') {
            match (group, k.trim()) {
                ("General", "AccentColor") => accent = parse(v),
                ("Colors:Selection", "BackgroundNormal") => selection = parse(v),
                _ => {}
            }
        }
    }
    accent.or(selection)
}

fn look_file() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config"))
        })?;
    Some(base.join("openmodx").join("colors.json"))
}

impl Look {
    /// The colours chosen last, kept for every project.
    pub fn load() -> Look {
        look_file()
            .and_then(|f| std::fs::read(f).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    /// Keeps the colours for next time: written beside the file, then
    /// moved over it, so a crash leaves the old one whole.
    pub fn save(&self) {
        let Some(f) = look_file() else { return };
        let Some(dir) = f.parent() else { return };
        let _ = std::fs::create_dir_all(dir);
        let tmp = f.with_extension("json.tmp");
        if let Ok(b) = serde_json::to_vec_pretty(self) {
            if std::fs::write(&tmp, b).is_ok() {
                let _ = std::fs::rename(&tmp, &f);
            }
        }
    }

    /// The colour chosen for `name`, or `usual`.
    pub fn color(&self, name: &str, usual: Color32) -> Color32 {
        self.colors.get(name).copied().map(rgb).unwrap_or(usual)
    }

    pub fn accent_color(&self) -> Color32 {
        match self.accent {
            Accent::Desktop => desktop_accent(),
            Accent::Color(c) => rgb(c),
        }
    }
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
                own: None,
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
                own: None,
            },
        }
    }
}

impl Theme {
    /// The palette with `look`'s accent and own colour.
    pub fn palette_with(self, look: &Look) -> Palette {
        let mut p = self.palette();
        let a = look.accent_color();
        p.accent = a;
        // Dark text on a light accent (yellow, teal), as Plasma does.
        let light = 0.299 * a.r() as f32 + 0.587 * a.g() as f32 + 0.114 * a.b() as f32 > 170.0;
        p.on_accent = if light {
            Color32::from_rgb(35, 38, 41)
        } else {
            Color32::WHITE
        };
        p.hover = Palette::mix(p.view, a, if p.dark { 0.2 } else { 0.17 });
        p.cursor = if p.dark {
            Palette::mix(a, Color32::WHITE, 0.25)
        } else {
            Palette::mix(a, Color32::BLACK, 0.25)
        };
        p.own = look.own.map(rgb);
        p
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
pub fn apply(ctx: &Context, pal: Palette) {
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

/// A round colour swatch, ringed when chosen.
pub fn swatch(ui: &mut egui::Ui, c: Color32, chosen: bool, tip: &str) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(egui::vec2(20.0, 20.0), egui::Sense::click());
    let p = ui.painter();
    if chosen {
        p.circle_stroke(
            r.center(),
            9.5,
            Stroke::new(2.0_f32, ui.visuals().text_color()),
        );
    } else if resp.hovered() {
        p.circle_stroke(
            r.center(),
            9.5,
            Stroke::new(1.0_f32, ui.visuals().text_color()),
        );
    }
    p.circle_filled(r.center(), 7.0, c);
    resp.on_hover_text(tip)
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

#[cfg(test)]
mod look_tests {
    use super::*;

    #[test]
    fn reads_the_accent_from_kdeglobals() {
        let t = "[Colors:Selection]\nBackgroundNormal=61,174,233\n\n[General]\nAccentColor=233,100,58\n";
        assert_eq!(kde_accent(t), Some(Color32::from_rgb(233, 100, 58)));
        let t = "[Colors:Selection]\nBackgroundNormal=61,174,233\n";
        assert_eq!(kde_accent(t), Some(Color32::from_rgb(61, 174, 233)));
        assert_eq!(kde_accent("[General]\nName=Breeze\n"), None);
    }

    #[test]
    fn a_light_accent_gets_dark_text() {
        let look = Look {
            accent: Accent::Color([0xE8, 0xCB, 0x2D]),
            ..Look::default()
        };
        assert_ne!(Theme::Dark.palette_with(&look).on_accent, Color32::WHITE);
        let look = Look {
            accent: Accent::Color([0x92, 0x6E, 0xE4]),
            ..Look::default()
        };
        assert_eq!(Theme::Dark.palette_with(&look).on_accent, Color32::WHITE);
    }
}
