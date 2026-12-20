//! Host checks for the measurement path (ADR 0016). Test-only: nothing here is built into the plugin.
//!
//! The plugin's `process` hands each frame's mono sample to [`Measure`] in host blocks of any
//! size. These tests run the same samples through in blocks of different sizes and check the
//! readings don't change with the block size, and that a stiff bass string reads true once the
//! stretch fit has settled. The tuner reports no latency and has no parameter that changes it,
//! so ADR 0078 doesn't apply here.

use crate::measure::Measure;
use crate::Shared;
use nice_plug::prelude::AtomicF32;
use std::f32::consts::TAU;
use std::sync::atomic::Ordering::Relaxed;

const SR: f32 = 48_000.0;

fn shared() -> Shared {
    Shared {
        freq: AtomicF32::new(0.0),
        level_db: AtomicF32::new(-120.0),
        fit_freq: AtomicF32::new(0.0),
    }
}

/// A plucked bass string: harmonics at 1/k with the fundamental at 0.4, the partials stretched
/// by stiffness `b`, and a decay of half a second.
fn pluck(hz: f32, b: f32, seconds: f32) -> Vec<f32> {
    (0..(seconds * SR) as usize)
        .map(|i| {
            let t = i as f32 / SR;
            let env = (-t / 0.5).exp();
            let mut v = 0.0;
            for k in 1..=8 {
                let kf = k as f32;
                let fk = kf * hz * (1.0 + b * kf * kf).sqrt();
                let level = if k == 1 { 0.4 } else { 1.0 };
                v += level / kf * (TAU * fk * t).sin();
            }
            0.2 * env * v
        })
        .collect()
}

/// The readings after every sample, when the samples come in host blocks of `block` frames.
/// Each block is pushed one sample at a time, the way `process` pushes a block's frames.
fn readings_in_blocks(x: &[f32], block: usize) -> Vec<(f32, f32)> {
    let mut measure = Measure::new(SR);
    let shared = shared();
    let mut out = Vec::with_capacity(x.len());
    for chunk in x.chunks(block) {
        for &sample in chunk {
            measure.push(sample, &shared);
            out.push((shared.freq.load(Relaxed), shared.fit_freq.load(Relaxed)));
        }
    }
    out
}

fn cents(a: f32, b: f32) -> f32 {
    1200.0 * (a / b).log2()
}

#[test]
fn the_readings_do_not_depend_on_the_host_block_size() {
    let x = pluck(41.20, 2e-4, 1.5);
    let reference = readings_in_blocks(&x, 512);
    for block in [1, 7, 64, 441, 480, 1024, 4096] {
        assert!(readings_in_blocks(&x, block) == reference, "block of {block} frames differs");
    }
}

#[test]
fn a_stiff_bass_string_reads_true_once_the_fit_has_settled() {
    // Stiffness B = 2e-4 pulls the fast tracker sharp (ADR 0019); the fit should not be.
    let x = pluck(41.20, 2e-4, 2.0);
    let readings = readings_in_blocks(&x, 480);
    let (_, fit) = readings.last().copied().unwrap();
    assert!(fit > 0.0, "no settled fit");
    assert!(cents(fit, 41.20).abs() < 0.5, "fit {fit:.3} Hz is {:+.2} cents off", cents(fit, 41.20));
}

#[test]
fn the_fit_waits_for_the_note_to_hold_its_window() {
    let x = pluck(82.41, 0.0, 0.3);
    let readings = readings_in_blocks(&x, 64);
    assert!(readings.iter().all(|&(_, fit)| fit == 0.0), "a fit came before 0.4 s");
}

#[test]
fn silence_clears_the_note_and_the_fit() {
    let mut x = pluck(55.0, 0.0, 1.5);
    x.extend(std::iter::repeat(0.0).take((1.5 * SR) as usize));
    let readings = readings_in_blocks(&x, 512);
    let (freq, fit) = readings.last().copied().unwrap();
    assert_eq!((freq, fit), (0.0, 0.0));
}
