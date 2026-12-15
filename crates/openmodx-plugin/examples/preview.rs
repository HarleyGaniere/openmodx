//! The plugin's window in a plain desktop window, for working on the
//! editor without a DAW or a MODX. It shows a made-up MODX playing a
//! made-up Performance; `--empty` shows it with nothing connected, and
//! `--light` and `--dark` pick a theme instead of following the desktop's.
//! `--page NAME` opens on another page.
//!
//!     cargo run -p openmodx-plugin --example preview

use std::sync::{Arc, RwLock};

use openmodx_plugin::editor::{Editor, Page};
use openmodx_plugin::modx::{PartSummary, State, Summary};
use openmodx_plugin::theme::{self, Theme};

struct App {
    state: State,
    editor: Editor,
}

impl eframe::App for App {
    fn update(&mut self, ctx: &eframe::egui::Context, _frame: &mut eframe::Frame) {
        self.editor.ui(ctx, &self.state, &mut |_| {});
    }
}

fn flag(name: &str) -> bool {
    std::env::args().any(|a| a == name)
}

fn demo() -> State {
    let part = |number, name: &str, category: &str| PartSummary {
        number,
        name: name.into(),
        category: category.into(),
    };
    State {
        port: Some("MODX:MODX MIDI 1 20:0".into()),
        version: Some([0x0F, 0x00, 0x00, 0x7F]),
        performance: Some(Summary {
            name: "CFX + FM EP".into(),
            parts: vec![
                part(1, "CFX + FM EP", "Piano / Acoustic"),
                part(2, "PIANO", "Piano / Acoustic"),
                part(3, "PIANO", "Piano / Acoustic"),
                part(4, "PIANO", "Piano / Acoustic"),
                part(5, "KEYBOARD", "Keyboard / FM Piano"),
            ],
        }),
        busy: false,
        message: None,
    }
}

fn main() -> eframe::Result {
    let state = if flag("--empty") {
        State {
            message: Some("Looking for the MODX: is it on and plugged in by USB?".into()),
            ..State::default()
        }
    } else {
        demo()
    };
    eframe::run_native(
        "OpenMODX preview",
        eframe::NativeOptions {
            viewport: eframe::egui::ViewportBuilder::default().with_inner_size([900.0, 600.0]),
            ..Default::default()
        },
        Box::new(move |cc| {
            theme::load_fonts(&cc.egui_ctx);
            let choice = if flag("--light") {
                Some(Theme::Light)
            } else if flag("--dark") {
                Some(Theme::Dark)
            } else {
                None
            };
            let mut editor = Editor::new(Arc::new(RwLock::new(choice)));
            let args: Vec<String> = std::env::args().collect();
            if let Some(name) = args
                .iter()
                .position(|a| a == "--page")
                .and_then(|i| args.get(i + 1))
            {
                if let Some(p) = Page::ALL
                    .into_iter()
                    .find(|p| p.name().eq_ignore_ascii_case(name))
                {
                    editor.show_page(p);
                }
            }
            Ok(Box::new(App { state, editor }))
        }),
    )
}
