//! The Lanes page: the takes rendered through the MODX, one lane each,
//! against a shared timeline.

use nih_plug_egui::egui::{self, Color32, RichText, Ui};

use crate::library::{date, short};
use crate::modx::{Command, State};
use crate::render::Take;
use crate::theme::{Palette, NEUTRAL};

const LANE: f32 = 64.0;
const HEAD: f32 = 170.0;

#[derive(Default)]
pub struct LanesPage {
    picked: Option<std::path::PathBuf>,
}

impl LanesPage {
    pub fn ui(&mut self, ui: &mut Ui, state: &State, send: &mut dyn FnMut(Command), pal: &Palette) {
        let dir = state.folders.renders();
        ui.horizontal(|ui| {
            ui.label(RichText::new("Lanes").size(22.0).color(pal.text));
            ui.add_space(8.0);
            ui.label(RichText::new(format!("Takes in {}", short(&dir))).color(pal.dim));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Look again").clicked() {
                    send(Command::Rescan);
                }
                if ui
                    .button("Open the folder")
                    .on_hover_text("Drag takes from there onto the DAW's tracks")
                    .clicked()
                {
                    let _ = std::fs::create_dir_all(&dir);
                    let _ = std::process::Command::new("xdg-open").arg(&dir).spawn();
                }
            });
        });
        if let Some(f) = state.render.done {
            ui.add(egui::ProgressBar::new(f).text("Rendering…"));
        } else if let Some(m) = &state.render.message {
            ui.label(RichText::new(m).color(pal.dim));
        }
        ui.add_space(8.0);
        let takes = state.takes.clone();
        if takes.is_empty() {
            ui.label(
                RichText::new("No takes yet. Render one from the MIDI page: it plays a MIDI file into the MODX and records what comes back.")
                    .color(pal.dim),
            );
            return;
        }
        let longest = takes.iter().map(|t| t.seconds).fold(1.0, f64::max);
        let (ruler, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 18.0), egui::Sense::hover());
        let span =
            egui::Rect::from_min_max(egui::pos2(ruler.left() + HEAD, ruler.top()), ruler.max);
        draw_ruler(ui, span, longest, pal);
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (i, take) in takes.iter().enumerate() {
                    if self.lane(ui, i, take, longest, pal).clicked() {
                        self.picked = Some(take.path.clone());
                    }
                }
            });
    }

    fn lane(
        &self,
        ui: &mut Ui,
        i: usize,
        take: &Take,
        longest: f64,
        pal: &Palette,
    ) -> egui::Response {
        let (rect, r) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), LANE), egui::Sense::click());
        let p = ui.painter_at(rect);
        let picked = self.picked.as_ref() == Some(&take.path);
        let head = egui::Rect::from_min_size(rect.min, egui::vec2(HEAD - 6.0, LANE - 4.0));
        p.rect_filled(head, 3.0, if picked { pal.accent } else { pal.header });
        let name = take
            .path
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let text = if picked { pal.on_accent } else { pal.text };
        let dim = if picked { pal.on_accent } else { pal.dim };
        p.text(
            head.left_top() + egui::vec2(8.0, 8.0),
            egui::Align2::LEFT_TOP,
            name,
            egui::FontId::proportional(13.0),
            text,
        );
        let when = std::fs::metadata(&take.path)
            .and_then(|m| m.modified())
            .ok()
            .map(|t| format!(" · {}", date(t)))
            .unwrap_or_default();
        p.text(
            head.left_top() + egui::vec2(8.0, 30.0),
            egui::Align2::LEFT_TOP,
            format!("{:.1} s{when}", take.seconds),
            egui::FontId::proportional(11.0),
            dim,
        );
        let body = egui::Rect::from_min_max(
            egui::pos2(rect.left() + HEAD, rect.top()),
            egui::pos2(rect.right(), rect.bottom() - 4.0),
        );
        p.rect_filled(body, 3.0, pal.view);
        let w = (take.seconds / longest) as f32 * body.width();
        let block = egui::Rect::from_min_size(body.min, egui::vec2(w, body.height()));
        let color = [
            Color32::from_rgb(61, 174, 233),
            Color32::from_rgb(39, 174, 96),
            NEUTRAL,
        ][i % 3];
        p.rect_filled(block, 3.0, pal.block_fill(color));
        let mid = block.center().y;
        let n = take.peaks.len().max(1);
        let cols = w.max(1.0) as usize;
        for x in 0..cols {
            let a = x * n / cols;
            let b = ((x + 1) * n / cols).max(a + 1).min(n);
            let peak = take.peaks[a.min(n - 1)..b]
                .iter()
                .fold(0f32, |m, v| m.max(*v));
            let h = peak.min(1.0) * (block.height() / 2.0 - 3.0);
            let px = block.left() + x as f32 + 0.5;
            p.line_segment(
                [egui::pos2(px, mid - h), egui::pos2(px, mid + h)],
                egui::Stroke::new(1.0_f32, pal.wave(color)),
            );
        }
        r.on_hover_text(short(&take.path))
    }
}

fn draw_ruler(ui: &Ui, rect: egui::Rect, seconds: f64, pal: &Palette) {
    let p = ui.painter_at(rect);
    let step = [1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0]
        .into_iter()
        .find(|s| (s / seconds) as f32 * rect.width() > 50.0)
        .unwrap_or(120.0);
    let mut t = 0.0;
    while t <= seconds {
        let x = rect.left() + (t / seconds) as f32 * rect.width();
        p.line_segment(
            [
                egui::pos2(x, rect.bottom() - 5.0),
                egui::pos2(x, rect.bottom()),
            ],
            egui::Stroke::new(1.0_f32, pal.dim),
        );
        p.text(
            egui::pos2(x + 3.0, rect.top()),
            egui::Align2::LEFT_TOP,
            format!("{}:{:02}", t as u32 / 60, t as u32 % 60),
            egui::FontId::proportional(10.0),
            pal.dim,
        );
        t += step;
    }
}
