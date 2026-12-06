//! A minimal standalone guitar tuner. It opens a microphone or audio interface directly, so no
//! DAW or plugin host is needed.
//!
//! ```text
//! cargo run --release -p tuner-mic                 use the default input
//! cargo run --release -p tuner-mic -- --input NAME start on the first input whose name contains NAME
//! ```
//!
//! The input can also be changed in the window.
//!
//! The input runs at the device's own sample rate and channel count, so it works with devices
//! that refuse the fixed format the plugin's standalone asks for.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use anyhow::{bail, Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat};
use eframe::egui::{self, Color32, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tuner::analyzer::Analyzer;
use tuner::notes::{self, Tuning};

/// Within this many cents a string counts as in tune.
const IN_TUNE_CENTS: f32 = 2.0;

// The palette the other Open plugins use.
const BACKGROUND: Color32 = Color32::from_rgb(18, 22, 28);
const PANEL: Color32 = Color32::from_rgb(27, 34, 43);
const SEGMENT: Color32 = Color32::from_rgb(36, 44, 55);
const LABEL: Color32 = Color32::from_rgb(130, 142, 158);
const TEXT: Color32 = Color32::from_gray(225);
const GREEN: Color32 = Color32::from_rgb(92, 204, 120);
const AMBER: Color32 = Color32::from_rgb(255, 196, 70);
const DIM: Color32 = Color32::from_rgb(70, 80, 94);

const TUNING_CHOICES: [(Tuning, &str); 10] = [
    (Tuning::Chromatic, "Chromatic"),
    (Tuning::GuitarStandard, "Guitar: Standard"),
    (Tuning::GuitarHalfDown, "Guitar: Half step down"),
    (Tuning::GuitarDropD, "Guitar: Drop D"),
    (Tuning::GuitarDadgad, "Guitar: DADGAD"),
    (Tuning::GuitarOpenG, "Guitar: Open G"),
    (Tuning::Guitar7String, "Guitar: 7-string"),
    (Tuning::Bass4String, "Bass: 4-string"),
    (Tuning::Bass5String, "Bass: 5-string"),
    (Tuning::BassDropD, "Bass: Drop D"),
];

/// The audio thread writes the latest pitch here and the window reads it. Zero means no note.
#[derive(Default)]
struct Shared {
    freq: AtomicU32,
    /// The last error the input stream reported.
    error: Mutex<Option<String>>,
}

/// An open input stream. The stream stops when this is dropped.
struct Input {
    _stream: cpal::Stream,
    device: String,
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let filter = args
        .iter()
        .position(|a| a == "--input")
        .and_then(|i| args.get(i + 1))
        .cloned();

    eframe::run_native(
        "Guitar Tuner",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_title("Guitar Tuner")
                .with_inner_size([420.0, 440.0])
                .with_min_inner_size([420.0, 440.0])
                .with_icon(icon()),
            ..Default::default()
        },
        Box::new(move |cc| {
            let mut visuals = egui::Visuals::dark();
            visuals.panel_fill = BACKGROUND;
            cc.egui_ctx.set_visuals(visuals);
            let mut app = TunerApp {
                shared: Arc::default(),
                input: None,
                devices: input_names(),
                a4: 440.0,
                tuning: Tuning::Chromatic,
            };
            app.connect(filter.as_deref());
            Ok(Box::new(app))
        }),
    )
}

/// The window and taskbar icon: a tuner needle pointing straight up, in tune.
fn icon() -> egui::IconData {
    const SIZE: u32 = 64;
    let mut rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let (dx, dy) = (x as f32 - 31.5, y as f32 - 31.5);
            let radius = dx.hypot(dy);
            let needle = dx.abs() < 3.0 && (-22.0..16.0).contains(&dy);
            let hub = dx.hypot(dy - 16.0) < 7.0;
            let color = if radius > 31.5 {
                Color32::TRANSPARENT
            } else if needle || hub {
                GREEN
            } else {
                PANEL
            };
            rgba.extend_from_slice(&color.to_array());
        }
    }
    egui::IconData {
        rgba,
        width: SIZE,
        height: SIZE,
    }
}

fn device_name(device: &cpal::Device) -> String {
    device
        .description()
        .map(|d| d.name().to_string())
        .unwrap_or_else(|_| "Unknown device".to_string())
}

fn input_names() -> Vec<String> {
    cpal::default_host()
        .input_devices()
        .map(|devices| devices.map(|d| device_name(&d)).collect())
        .unwrap_or_default()
}

fn open_input(filter: Option<&str>, shared: Arc<Shared>) -> Result<Input> {
    let host = cpal::default_host();
    let device = match filter {
        None => host
            .default_input_device()
            .context("There is no default input device")?,
        Some(part) => host
            .input_devices()?
            .find(|d| device_name(d).contains(part))
            .with_context(|| format!("No input device name contains {part:?}"))?,
    };

    let supported = device
        .default_input_config()
        .context("The input device has no usable format")?;
    let sample_format = supported.sample_format();
    let sample_rate = supported.sample_rate();
    let channels = supported.channels();
    let config = supported.config();

    let stream = match sample_format {
        SampleFormat::F32 => build::<f32>(&device, config, channels, sample_rate, shared)?,
        SampleFormat::I16 => build::<i16>(&device, config, channels, sample_rate, shared)?,
        SampleFormat::I32 => build::<i32>(&device, config, channels, sample_rate, shared)?,
        SampleFormat::U16 => build::<u16>(&device, config, channels, sample_rate, shared)?,
        other => bail!("The input device uses an unsupported sample format ({other:?})"),
    };
    stream.play().context("Could not start the input stream")?;

    Ok(Input {
        _stream: stream,
        device: device_name(&device),
    })
}

/// Builds an input stream that mixes each frame to mono and feeds the analyzer.
fn build<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    channels: u16,
    sample_rate: u32,
    shared: Arc<Shared>,
) -> Result<cpal::Stream>
where
    T: cpal::SizedSample,
    f32: FromSample<T>,
{
    let channels = channels as usize;
    let errors = shared.clone();
    // Owned by the audio callback, which only shares the atomic pitch.
    let mut analyzer = Analyzer::new(sample_rate as f32);
    let stream = device.build_input_stream::<T, _, _>(
        config,
        move |data: &[T], _: &cpal::InputCallbackInfo| {
            for frame in data.chunks_exact(channels) {
                let sum: f32 = frame.iter().map(|s| s.to_sample::<f32>()).sum();
                if analyzer.push(sum / channels as f32) {
                    let freq = analyzer.freq().unwrap_or(0.0);
                    shared.freq.store(freq.to_bits(), Ordering::Relaxed);
                }
            }
        },
        move |err| {
            if let Ok(mut error) = errors.error.lock() {
                *error = Some(err.to_string());
            }
        },
        None,
    )?;
    Ok(stream)
}

struct TunerApp {
    shared: Arc<Shared>,
    /// `None` when no input could be opened.
    input: Option<Input>,
    devices: Vec<String>,
    a4: f32,
    tuning: Tuning,
}

impl TunerApp {
    /// Closes the current input and opens the one whose name contains `filter`, or the default.
    fn connect(&mut self, filter: Option<&str>) {
        self.input = None;
        // A fresh `Shared`, so nothing from the old stream shows up for the new one.
        self.shared = Arc::default();
        match open_input(filter, self.shared.clone()) {
            Ok(input) => self.input = Some(input),
            Err(err) => {
                if let Ok(mut error) = self.shared.error.lock() {
                    *error = Some(format!("{err:#}"));
                }
            }
        }
    }

    fn input_picker(&mut self, ui: &mut egui::Ui) {
        let current = self.input.as_ref().map(|i| i.device.clone());
        let mut chosen = None;
        let mut reconnect = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Input").color(LABEL));
            let combo = egui::ComboBox::from_id_salt("input")
                .width(270.0)
                .truncate()
                .selected_text(current.as_deref().unwrap_or("None"))
                .show_ui(ui, |ui| {
                    for name in &self.devices {
                        let selected = current.as_ref() == Some(name);
                        if ui.selectable_label(selected, name).clicked() {
                            chosen = Some(name.clone());
                        }
                    }
                });
            // Look for newly plugged in devices each time the list is opened.
            if combo.response.clicked() {
                self.devices = input_names();
            }
            reconnect = ui.button("Retry").clicked();
        });

        if let Some(name) = chosen {
            self.connect(Some(&name));
        } else if reconnect {
            self.devices = input_names();
            self.connect(current.as_deref());
        }

        let error = self.shared.error.lock().ok().and_then(|e| e.clone());
        if let Some(error) = error {
            ui.label(RichText::new(error).small().color(AMBER));
        }
    }
}

impl eframe::App for TunerApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| self.contents(ui));
    }
}

impl TunerApp {
    fn contents(&mut self, ui: &mut egui::Ui) {
        // The pitch arrives about 60 times a second; keep the window redrawing at a similar rate.
        ui.ctx().request_repaint_after(Duration::from_millis(16));

        let freq = f32::from_bits(self.shared.freq.load(Ordering::Relaxed));
        let reading = (freq > 0.0).then(|| notes::reading(freq, self.a4, self.tuning));

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("tuning")
                .selected_text(
                    TUNING_CHOICES
                        .iter()
                        .find(|(t, _)| *t == self.tuning)
                        .map_or("", |(_, name)| name),
                )
                .show_ui(ui, |ui| {
                    for (tuning, name) in TUNING_CHOICES {
                        ui.selectable_value(&mut self.tuning, tuning, name);
                    }
                });
            ui.label(RichText::new("A4").color(LABEL));
            ui.add(
                egui::DragValue::new(&mut self.a4)
                    .range(415.0..=466.0)
                    .speed(0.1)
                    .suffix(" Hz"),
            );
        });
        self.input_picker(ui);

        ui.add_space(12.0);
        ui.vertical_centered(|ui| {
            let (letter, octave, color) = match reading {
                Some(r) => (
                    notes::note_letter(r.target).to_string(),
                    notes::note_octave(r.target).to_string(),
                    if r.cents.abs() <= IN_TUNE_CENTS {
                        GREEN
                    } else {
                        TEXT
                    },
                ),
                None => ("–".to_string(), String::new(), LABEL),
            };
            ui.horizontal(|ui| {
                ui.add_space((ui.available_width() - 150.0).max(0.0) / 2.0);
                ui.label(RichText::new(letter).size(110.0).strong().color(color));
                ui.label(RichText::new(octave).size(36.0).color(LABEL));
            });

            let details = match reading {
                Some(r) => format!("{freq:.1} Hz   {:+.0} cents", r.cents),
                None => "— Hz".to_string(),
            };
            ui.label(RichText::new(details).size(18.0).color(TEXT));
        });

        ui.add_space(14.0);
        let cents = reading.map(|r| r.cents);
        meter(ui, cents);

        ui.add_space(10.0);
        ui.vertical_centered(|ui| {
            let (text, color) = match reading {
                None => ("Play a string".to_string(), LABEL),
                Some(r) if r.cents.abs() <= IN_TUNE_CENTS => ("In tune".to_string(), GREEN),
                Some(r) if r.cents < 0.0 => ("Too low: tighten".to_string(), AMBER),
                Some(_) => ("Too high: loosen".to_string(), AMBER),
            };
            ui.label(RichText::new(text).size(16.0).color(color));
        });

        let strings = self.tuning.strings();
        if !strings.is_empty() {
            ui.add_space(14.0);
            let target = reading.map(|r| r.target);
            ui.columns(strings.len(), |columns| {
                for (column, &midi) in columns.iter_mut().zip(strings) {
                    let active = target == Some(midi);
                    let in_tune = active && reading.is_some_and(|r| r.cents.abs() <= IN_TUNE_CENTS);
                    let color = match (active, in_tune) {
                        (true, true) => GREEN,
                        (true, false) => TEXT,
                        _ => LABEL,
                    };
                    column.vertical_centered(|ui| {
                        ui.label(
                            RichText::new(notes::note_name(midi))
                                .size(16.0)
                                .strong()
                                .color(color),
                        );
                    });
                }
            });
        }
    }
}

/// A bar from 50 cents flat to 50 cents sharp, with a marker at the current error.
fn meter(ui: &mut egui::Ui, cents: Option<f32>) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 22.0), Sense::hover());
    let painter = ui.painter();
    let x = |c: f32| rect.left() + rect.width() * (c.clamp(-50.0, 50.0) / 100.0 + 0.5);

    painter.rect_filled(rect, 6.0, SEGMENT);
    let zone = Rect::from_min_max(
        Pos2::new(x(-IN_TUNE_CENTS), rect.top()),
        Pos2::new(x(IN_TUNE_CENTS), rect.bottom()),
    );
    painter.rect_filled(zone, 0.0, Color32::from_rgba_unmultiplied(92, 204, 120, 60));
    painter.line_segment(
        [
            Pos2::new(rect.center().x, rect.top()),
            Pos2::new(rect.center().x, rect.bottom()),
        ],
        Stroke::new(1.0, DIM),
    );

    if let Some(c) = cents {
        let color = if c.abs() <= IN_TUNE_CENTS {
            GREEN
        } else {
            AMBER
        };
        painter.line_segment(
            [
                Pos2::new(x(c), rect.top() - 5.0),
                Pos2::new(x(c), rect.bottom() + 5.0),
            ],
            Stroke::new(4.0, color),
        );
    }

    ui.horizontal(|ui| {
        ui.label(RichText::new("flat").small().color(LABEL));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new("sharp").small().color(LABEL));
        });
    });
}
