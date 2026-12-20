//! The two readings the display shows, from the input one sample at a time.
//!
//! The fast needle comes from [`Analyzer`] (`analyzer.rs`, `pitch.rs`, unchanged from Open Guitar
//! Tuner). The cents readout comes from the [`StretchFit`] (ADR 0019): it runs only after the
//! fast note has held for 0.4 s, then twice a second, and it starts again on a new note. Nothing
//! here allocates after [`Measure::new`], so [`Measure::push`] is safe on the audio thread.

use crate::analyzer::Analyzer;
use crate::stretch_fit::StretchFit;
use crate::Shared;
use std::sync::atomic::Ordering::Relaxed;

/// The analyzer measures 60 times a second, so this runs the fit twice a second.
const ANALYSES_PER_FIT: u32 = 30;
/// The fit waits until the fast note has held for the length of its window (0.4 s at 60 a second).
const ANALYSES_HELD_FOR_FIT: u32 = 24;
/// A new note: the fast reading has moved by more than a semitone (2^(1/12)).
const SEMITONE: f32 = 1.059_463_1;

pub struct Measure {
    analyzer: Analyzer,
    fit: StretchFit,
    /// The fast reading at the last measurement, to tell a new note from the same one.
    last_freq: Option<f32>,
    /// Measurements in a row on the same note.
    held: u32,
    since_fit: u32,
}

impl Measure {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            analyzer: Analyzer::new(sample_rate),
            fit: StretchFit::new(sample_rate),
            last_freq: None,
            held: 0,
            since_fit: 0,
        }
    }

    pub fn reset(&mut self) {
        self.analyzer.reset();
        self.clear_note();
    }

    /// Forgets the fit and the note it was following.
    fn clear_note(&mut self) {
        self.fit.reset();
        self.last_freq = None;
        self.held = 0;
        self.since_fit = 0;
    }

    /// Adds one mono sample. When a measurement finishes, stores the fast reading, the level and
    /// (once the note has settled) the fit's reading in `shared`.
    pub fn push(&mut self, sample: f32, shared: &Shared) {
        self.fit.push(sample);
        if !self.analyzer.push(sample) {
            return;
        }
        let freq = self.analyzer.freq();
        shared.freq.store(freq.unwrap_or(0.0), Relaxed);
        shared.level_db.store(self.analyzer.level_db(), Relaxed);

        let Some(freq) = freq else {
            self.clear_note();
            shared.fit_freq.store(0.0, Relaxed);
            return;
        };
        let same_note = self.last_freq.is_some_and(|last| freq.max(last) / freq.min(last) < SEMITONE);
        if !same_note {
            self.clear_note();
            shared.fit_freq.store(0.0, Relaxed);
        }
        self.last_freq = Some(freq);
        self.held = self.held.saturating_add(1);
        self.since_fit += 1;
        if self.held >= ANALYSES_HELD_FOR_FIT && self.since_fit >= ANALYSES_PER_FIT {
            self.since_fit = 0;
            let fit = self.fit.estimate(freq).unwrap_or(0.0);
            shared.fit_freq.store(fit, Relaxed);
        }
    }
}
