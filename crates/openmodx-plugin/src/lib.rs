//! OpenMODX: the Yamaha MODX from a CLAP or VST3 plugin on Linux.
//!
//! The plugin passes its audio straight through, so it can sit on any
//! track. It talks to the MODX over the MODX's own USB MIDI port, on a
//! thread of its own ([`modx`]), and shows what it reads in its window
//! ([`editor`]), in KDE's Breeze look ([`theme`]).

// nih-plug's VST3 export macro trips a lint of newer compilers; the
// warning is its, not this crate's.
#![allow(unknown_lints, semicolon_in_expressions_from_non_local_macros)]

use std::sync::{Arc, Mutex, RwLock};

use nih_plug::prelude::*;
use nih_plug_egui::{create_egui_editor, EguiState};

pub mod audition;
pub mod backup_page;
pub mod browser;
mod desktop;
pub mod edit_page;
pub mod editor;
pub mod lanes;
pub mod lanes_view;
pub mod librarian;
pub mod library;
pub mod live_sets_page;
pub mod livesets;
pub mod midi_editor;
pub mod midi_in_page;
pub mod modx;
pub mod monitor;
pub mod monitor_page;
pub mod performance_page;
pub mod render;
pub mod sampler;
pub mod sampler_page;
pub mod song;
pub mod system_page;
pub mod takes;
pub mod theme;
pub mod thru;

pub struct OpenModxPlugin {
    params: Arc<PluginParams>,
    modx: Arc<modx::Modx>,
    monitor: Arc<monitor::Monitor>,
    audition: Arc<audition::Audition>,
    /// Where the DAW is, from the audio thread, for the lanes.
    clock: Arc<lanes::Clock>,
    lanes: Arc<lanes::Lanes>,
    /// The lanes' audio takes, played into the output.
    lane_audio: lanes::AudioOut,
    rate: f32,
    /// MIDI In: the thread sending on to the MODX, and the way to it.
    thru: Option<(thru::Thru, thru::Sender)>,
    /// What MIDI In sees, for its dialog.
    thru_status: Arc<thru::Status>,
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
    /// The MIDI takes and the lanes they're on.
    #[persist = "lanes"]
    arrangement: Arc<RwLock<takes::Arrangement>>,
    /// Where MIDI from the track goes on the MODX.
    #[persist = "midi-in"]
    midi_in: Arc<RwLock<thru::Routing>>,
    /// Tempo Sync and following the MODX's panel.
    #[persist = "follow"]
    follow: Arc<RwLock<modx::Kept>>,
}

impl Default for OpenModxPlugin {
    fn default() -> Self {
        let arrangement = Arc::new(RwLock::new(takes::Arrangement::default()));
        let modx = Arc::new(modx::Modx::default());
        let clock = modx.clock();
        let lanes = Arc::new(lanes::Lanes::new(
            arrangement.clone(),
            clock.clone(),
            modx.tap(),
        ));
        Self {
            params: Arc::new(PluginParams {
                arrangement,
                editor_state: EguiState::from_size_resizable(1100, 720, 760, 480),
                theme: Arc::new(RwLock::new(None)),
                monitor: Arc::new(RwLock::new(monitor::Settings::default())),
                port: Arc::new(RwLock::new(None)),
                kept: Arc::new(RwLock::new(None)),
                midi_in: Arc::new(RwLock::new(thru::Routing::default())),
                follow: Arc::default(),
            }),
            modx,
            monitor: Arc::new(monitor::Monitor::default()),
            audition: Arc::default(),
            clock,
            lanes,
            lane_audio: Default::default(),
            rate: 48_000.0,
            thru: None,
            thru_status: Arc::default(),
        }
    }
}

impl OpenModxPlugin {
    /// Starts the MIDI thread, on the port the project picked if it did.
    fn start_modx(&mut self) {
        if self.thru.is_none() {
            let modx = self.modx.clone();
            self.thru = Some(thru::Thru::start(
                self.params.midi_in.clone(),
                self.thru_status.clone(),
                Box::new(move || modx.port()),
                Box::new(|port| modx::output(port)),
            ));
        }
        let fresh = !self.modx.started();
        self.modx.start();
        let modx = self.modx.clone();
        self.lanes.start(
            library::Folders::default(),
            Box::new(move || modx.port()),
            Box::new(|port| modx::output(port)),
        );
        if fresh {
            if let Some(p) = self.params.port.read().unwrap().clone() {
                self.modx.send(modx::Command::UsePort(Some(p)));
            }
            let kept = *self.params.follow.read().unwrap();
            self.modx.send(modx::Command::SyncTempo(kept.tempo_sync));
            self.modx.send(modx::Command::AskPanel(kept.ask_panel));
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

    /// MIDI from the track, notes and controllers, goes on to the MODX.
    const MIDI_INPUT: MidiConfig = MidiConfig::MidiCCs;

    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn initialize(
        &mut self,
        _layout: &AudioIOLayout,
        config: &BufferConfig,
        _context: &mut impl InitContext<Self>,
    ) -> bool {
        self.audition.set_rate(config.sample_rate);
        self.rate = config.sample_rate;
        self.start_modx();
        // The monitor is as last chosen in any project, not as this one was
        // saved.
        let settings = monitor::Settings::load();
        *self.params.monitor.write().unwrap() = settings.clone();
        self.monitor.apply(&settings);
        true
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        self.start_modx();
        let modx = self.modx.clone();
        let follow = self.params.follow.clone();
        let editor = Mutex::new(editor::Editor::new(
            self.params.theme.clone(),
            self.params.port.clone(),
            self.params.kept.clone(),
            self.params.monitor.clone(),
            self.monitor.clone(),
            self.lanes.clone(),
            self.audition.clone(),
            (self.params.midi_in.clone(), self.thru_status.clone()),
        ));
        create_egui_editor(
            self.params.editor_state.clone(),
            (),
            |ctx, _| theme::load_fonts(ctx),
            move |ctx, _setter, _| {
                let state = modx.state();
                editor.lock().unwrap().ui(ctx, &state, &mut |c| {
                    // Kept with the project as they're changed.
                    match &c {
                        modx::Command::SyncTempo(on) => follow.write().unwrap().tempo_sync = *on,
                        modx::Command::AskPanel(a) => follow.write().unwrap().ask_panel = *a,
                        _ => {}
                    }
                    modx.send(c)
                });
            },
        )
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let t = context.transport();
        let sig = (
            t.time_sig_numerator.unwrap_or(4).max(1) as u32,
            t.time_sig_denominator.unwrap_or(4).max(1) as u32,
        );
        self.clock.store(
            t.tempo.unwrap_or(120.0),
            sig,
            t.pos_beats().unwrap_or(0.0),
            t.playing,
        );
        // MIDI from the track goes on to the MODX; a full queue drops it
        // rather than wait.
        while let Some(event) = context.next_event() {
            if let (Some(nih_plug::midi::MidiResult::Basic(m)), Some((_, tx))) =
                (event.as_midi(), &mut self.thru)
            {
                let _ = tx.push(m);
            }
        }
        // The audio passes through untouched, with the Editor's audition
        // added.
        self.audition.mix(buffer.as_slice());
        // And the lanes' audio takes.
        self.lane_audio
            .mix(&self.lanes, buffer.as_slice(), self.rate);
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
