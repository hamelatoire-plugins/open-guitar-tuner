use nice_plug::prelude::*;
use nice_plug_egui::EguiEditorState;
use std::sync::atomic::Ordering;
use std::sync::Arc;

mod accessibility;
pub mod analyzer;
mod editor;
#[cfg(test)]
mod host_tests;
mod measure;
pub mod notes;
pub mod pitch;
mod stretch_fit;
// The update notice (ADR 0015): opt-in, off by default, one request a day at most.
pub mod update_check;

use measure::Measure;
use notes::Tuning;

/// What the audio thread hands to the editor.
pub struct Shared {
    /// The current pitch in Hz, or 0 when no note is playing.
    pub freq: AtomicF32,
    /// The input level in dBFS, for the level meter.
    pub level_db: AtomicF32,
    /// The stretch fit's fundamental in Hz (ADR 0019), or 0 when it has no settled reading yet.
    pub fit_freq: AtomicF32,
}

pub struct Tuner {
    params: Arc<TunerParams>,
    editor_state: Arc<EguiEditorState>,
    shared: Arc<Shared>,

    /// Created in `activate()`, once the sample rate is known.
    measure: Option<Measure>,
}

#[derive(Params)]
pub struct TunerParams {
    /// The pitch of A4 in Hz.
    #[id = "reference"]
    pub reference: FloatParam,

    #[id = "tuning"]
    pub tuning: EnumParam<Tuning>,

    /// Silences the output, so the audience doesn't hear you tune.
    #[id = "mute"]
    pub mute: BoolParam,
}

impl Default for TunerParams {
    fn default() -> Self {
        Self {
            reference: FloatParam::new(
                "Reference A4",
                440.0,
                FloatRange::Linear {
                    min: 415.0,
                    max: 466.0,
                },
            )
            .with_step_size(1.0)
            .with_unit(" Hz"),
            tuning: EnumParam::new("Tuning", Tuning::Chromatic),
            mute: BoolParam::new("Mute", false),
        }
    }
}

impl Default for Tuner {
    fn default() -> Self {
        Self {
            params: Arc::new(TunerParams::default()),
            editor_state: editor::default_state(),
            shared: Arc::new(Shared {
                freq: AtomicF32::new(0.0),
                level_db: AtomicF32::new(util::MINUS_INFINITY_DB),
                fit_freq: AtomicF32::new(0.0),
            }),
            measure: None,
        }
    }
}

impl Plugin for Tuner {
    const NAME: &'static str = "Tuner";
    const VENDOR: &'static str = "hamelatoire";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(1),
            main_output_channels: NonZeroU32::new(1),
            ..AudioIOLayout::const_default()
        },
    ];

    type Editor = editor::Editor;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        editor::create(
            self.editor_state.clone(),
            self.params.clone(),
            self.shared.clone(),
        )
    }

    fn activate(
        &mut self,
        _audio_io_layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        _context: &mut impl ActivateContext<Self>,
    ) -> bool {
        self.measure = Some(Measure::new(buffer_config.sample_rate));
        true
    }

    fn reset(&mut self) {
        if let Some(measure) = self.measure.as_mut() {
            measure.reset();
        }
        self.shared.fit_freq.store(0.0, Ordering::Relaxed);
        self.shared.freq.store(0.0, Ordering::Relaxed);
        self.shared
            .level_db
            .store(util::MINUS_INFINITY_DB, Ordering::Relaxed);
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        _context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let mute = self.params.mute.value();
        // Measuring only matters while someone can see the result.
        let mut measure = self
            .measure
            .as_mut()
            .filter(|_| self.editor_state.is_open());

        for mut samples in buffer.iter_samples() {
            if let Some(measure) = measure.as_deref_mut() {
                let channels = samples.len() as f32;
                let mono = samples.iter_mut().map(|s| *s).sum::<f32>() / channels;
                measure.push(mono, &self.shared);
            }
            if mute {
                for s in samples.iter_mut() {
                    *s = 0.0;
                }
            }
        }

        ProcessStatus::Normal
    }
}

impl ClapPlugin for Tuner {
    const CLAP_ID: &'static str = "com.hamelatoire.tuner";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("A guitar and bass tuner");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::Analyzer,
        ClapFeature::Utility,
        ClapFeature::Mono,
        ClapFeature::Stereo,
    ];
}

impl Vst3Plugin for Tuner {
    const VST3_CLASS_ID: [u8; 16] = *b"HamelatoireTuner";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[
        Vst3SubCategory::Fx,
        Vst3SubCategory::Analyzer,
        Vst3SubCategory::Tools,
    ];
}

nice_export_clap!(Tuner);
nice_export_vst3!(Tuner);
