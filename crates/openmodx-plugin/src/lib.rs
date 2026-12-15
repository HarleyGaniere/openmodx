//! OpenMODX: the Yamaha MODX from a CLAP or VST3 plugin on Linux.
//!
//! The plugin passes its audio straight through, so it can sit on any
//! track. It talks to the MODX over the MODX's own USB MIDI port, on a
//! thread of its own ([`modx`]), and shows what it reads in its window
//! ([`editor`]), in KDE's Breeze look ([`theme`]).

use std::sync::{Arc, Mutex, RwLock};

use nih_plug::prelude::*;
use nih_plug_egui::{create_egui_editor, EguiState};

mod desktop;
pub mod editor;
pub mod lanes_page;
pub mod librarian;
pub mod library;
pub mod midi_page;
pub mod modx;
pub mod monitor;
pub mod monitor_page;
pub mod performance_page;
pub mod render;
pub mod song;
pub mod system_page;
pub mod theme;

pub struct OpenModxPlugin {
    params: Arc<PluginParams>,
    modx: Arc<modx::Modx>,
    monitor: Arc<monitor::Monitor>,
}

#[derive(Params)]
struct PluginParams {
    #[persist = "editor-state"]
    editor_state: Arc<EguiState>,
    /// Breeze Light or Dark; none follows the desktop.
    #[persist = "theme"]
    theme: Arc<RwLock<Option<theme::Theme>>>,
    /// Hearing the MODX directly through JACK or PipeWire.
    /// The MIDI port picked for the MODX; none finds it by itself.
    #[persist = "port"]
    port: Arc<RwLock<Option<String>>>,
    /// The Performance kept with the project, as `.syx` bytes.
    #[persist = "performance"]
    kept: Arc<RwLock<Option<Vec<u8>>>>,
    #[persist = "monitor"]
    monitor: Arc<RwLock<monitor::Settings>>,
}

impl Default for OpenModxPlugin {
    fn default() -> Self {
        Self {
            params: Arc::new(PluginParams {
                editor_state: EguiState::from_size_resizable(1100, 720, 760, 480),
                theme: Arc::new(RwLock::new(None)),
                monitor: Arc::new(RwLock::new(monitor::Settings::default())),
                port: Arc::new(RwLock::new(None)),
                kept: Arc::new(RwLock::new(None)),
            }),
            modx: Arc::new(modx::Modx::default()),
            monitor: Arc::new(monitor::Monitor::default()),
        }
    }
}

impl OpenModxPlugin {
    /// Starts the MIDI thread, on the port the project picked if it did.
    fn start_modx(&self) {
        let fresh = !self.modx.started();
        self.modx.start();
        if fresh {
            if let Some(p) = self.params.port.read().unwrap().clone() {
                self.modx.send(modx::Command::UsePort(Some(p)));
            }
        }
    }
}

impl Plugin for OpenModxPlugin {
    const NAME: &'static str = "OpenMODX";
    const VENDOR: &'static str = "OpenMODX";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout {
        main_input_channels: NonZeroU32::new(2),
        main_output_channels: NonZeroU32::new(2),
        ..AudioIOLayout::const_default()
    }];

    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn initialize(
        &mut self,
        _layout: &AudioIOLayout,
        _config: &BufferConfig,
        _context: &mut impl InitContext<Self>,
    ) -> bool {
        self.start_modx();
        // The project may have had the monitor on.
        let settings = self.params.monitor.read().unwrap().clone();
        self.monitor.apply(&settings);
        true
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        self.start_modx();
        let modx = self.modx.clone();
        let editor = Mutex::new(editor::Editor::new(
            self.params.theme.clone(),
            self.params.port.clone(),
            self.params.kept.clone(),
            self.params.monitor.clone(),
            self.monitor.clone(),
        ));
        create_egui_editor(
            self.params.editor_state.clone(),
            (),
            |ctx, _| theme::load_fonts(ctx),
            move |ctx, _setter, _| {
                let state = modx.state();
                editor
                    .lock()
                    .unwrap()
                    .ui(ctx, &state, &mut |c| modx.send(c));
            },
        )
    }

    fn process(
        &mut self,
        _buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        _context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        // The audio passes through untouched.
        ProcessStatus::Normal
    }
}

impl ClapPlugin for OpenModxPlugin {
    const CLAP_ID: &'static str = "io.github.harleyganiere.openmodx";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Edit the Yamaha MODX");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Utility];
}

impl Vst3Plugin for OpenModxPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"OpenMODXPlugHG01";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::Tools];
}

nih_export_clap!(OpenModxPlugin);
nih_export_vst3!(OpenModxPlugin);
