use crate::accessibility::{arrow_steps, hold_arrow_keys};
use crate::notes::{self, Tuning};
use crate::update_check::{self, Notice, Updates};
use crate::{Shared, TunerParams};
use egui::{self, Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use nice_plug::{context::gui::GuiContext, editor::dpi::LogicalSize, prelude::*};
use nice_plug_egui::{
    create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp, RepaintNotifier,
};
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// Within this many cents a string counts as in tune (green). The fit's readout is good to a tenth
/// of a cent (ADR 0019), so the in-tune band is that tight.
const IN_TUNE_CENTS: f32 = 0.5;
/// Within this many cents it is close (amber); beyond it, far (red). ADR 0019.
const CLOSE_CENTS: f32 = 5.0;
/// How long the last note stays on screen after the string stops ringing.
const HOLD_SECONDS: f64 = 1.5;
/// How far the strobe stripes move per second for each cent of error.
const STROBE_PX_PER_CENT: f32 = 6.0;
/// The row under the strings, for the update menu (ADR 0015).
const FOOTER_HEIGHT: f32 = 24.0;
const UPDATE_MENU_WIDTH: f32 = 170.0;
/// The A4 range the reference control allows, in Hz.
const REFERENCE_RANGE: std::ops::RangeInclusive<f32> = 415.0..=466.0;

// The palette the other Open plugins use.
const BACKGROUND: Color32 = Color32::from_rgb(18, 22, 28);
const PANEL: Color32 = Color32::from_rgb(27, 34, 43);
const SEGMENT: Color32 = Color32::from_rgb(36, 44, 55);
const LABEL: Color32 = Color32::from_rgb(130, 142, 158);
const TEXT: Color32 = Color32::from_gray(225);
const ACCENT: Color32 = Color32::from_rgb(72, 176, 235);
const GREEN: Color32 = Color32::from_rgb(92, 204, 120);
const AMBER: Color32 = Color32::from_rgb(255, 196, 70);
const RED: Color32 = Color32::from_rgb(240, 96, 86);
/// Scale ticks and idle stripes: a non-text mark, 3:1 or more on the segment (ADR 0017).
const DIM: Color32 = Color32::from_rgb(115, 127, 143);
/// Text on the segment, where LABEL falls short of 4.5:1 (ADR 0017).
const IDLE: Color32 = Color32::from_rgb(170, 180, 194);
const WARM: Color32 = Color32::from_rgb(255, 196, 70);

/// What the display remembers between frames.
#[derive(Default)]
struct View {
    /// The note last tuned to, kept for [`HOLD_SECONDS`] after the signal stops.
    target: Option<i32>,
    freq: f32,
    /// Smoothed cents, so the needle glides instead of twitching.
    cents: f32,
    last_seen: f64,
    strobe_offset: f32,
}

fn cents_color(cents: f32) -> Color32 {
    match cents.abs() {
        c if c <= IN_TUNE_CENTS => GREEN,
        c if c <= CLOSE_CENTS => AMBER,
        _ => RED,
    }
}

const WINDOW_SIZE: LogicalSize<f32> = LogicalSize::new(540.0, 390.0);

pub type Editor = EguiEditor<TunerEditor>;

pub fn default_state() -> Arc<EguiEditorState> {
    EguiEditorState::from_size(WINDOW_SIZE, 1.0)
}

pub fn create(
    editor_state: Arc<EguiEditorState>,
    params: Arc<TunerParams>,
    shared: Arc<Shared>,
) -> Option<Editor> {
    create_egui_editor(
        editor_state,
        RepaintNotifier::new(),
        EguiNiceSettings::new().with_resize_hint(ResizeHint::non_resizable()),
        TunerEditor {
            params,
            shared,
            gui: None,
            view: View::default(),
            updates: Updates::new(),
        },
    )
}

pub struct TunerEditor {
    params: Arc<TunerParams>,
    shared: Arc<Shared>,
    /// Only set while the window is open.
    gui: Option<GuiContext>,
    view: View,
    /// The opt-in update check and its header-style menu (ADR 0015).
    updates: Updates,
}

impl NiceEguiApp for TunerEditor {
    fn build(
        &mut self,
        ctx: egui::Context,
        gui: GuiContext,
        _frame: &mut nice_plug_egui::Frame,
    ) -> Result<(), nice_plug_egui::baseview::HandlerError> {
        let mut style = (*ctx.global_style()).clone();
        style.visuals = egui::Visuals::dark();
        style.visuals.panel_fill = BACKGROUND;
        style.visuals.selection.bg_fill = ACCENT.gamma_multiply(0.6);
        ctx.set_global_style(style);
        self.gui = Some(gui);
        // Only does anything if the player has turned the update check on (ADR 0015).
        self.updates.start();
        Ok(())
    }

    fn editor_closed(&mut self) {
        self.gui = None;
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut nice_plug_egui::Frame) {
        let Some(gui) = self.gui.as_ref() else {
            return;
        };
        let setter = &gui.param_setter();
        let (params, shared, view) = (&*self.params, &*self.shared, &mut self.view);
        let updates = &mut self.updates;

        // The needle and strobe animate, so draw every frame.
        ui.ctx().request_repaint();
        let now = ui.input(|i| i.time);
        let dt = ui.input(|i| i.stable_dt).min(0.1);

        let a4 = params.reference.value();
        let tuning = params.tuning.value();
        let freq = shared.freq.load(Ordering::Relaxed);
        if freq > 0.0 {
            let reading = notes::reading(freq, a4, tuning);
            if view.target != Some(reading.target) || now - view.last_seen > HOLD_SECONDS {
                // A new note: jump straight to it instead of sweeping across the scale.
                view.cents = reading.cents;
            } else {
                view.cents += (reading.cents - view.cents) * (1.0 - (-dt * 14.0).exp());
            }
            view.target = Some(reading.target);
            view.freq = freq;
            view.last_seen = now;
        }
        let held = now - view.last_seen;
        let live = freq > 0.0;
        let showing = view.target.filter(|_| held <= HOLD_SECONDS);
        // The stretch fit's cents (ADR 0019), for the same note the needle shows.
        let fit = shared.fit_freq.load(Ordering::Relaxed);
        let precise = (fit > 0.0)
            .then(|| notes::reading(fit, a4, tuning))
            .filter(|r| view.target == Some(r.target))
            .map(|r| r.cents)
            .filter(|_| showing.is_some());

        if live {
            view.strobe_offset += view.cents.clamp(-50.0, 50.0) * STROBE_PX_PER_CENT * dt;
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::default().fill(BACKGROUND).inner_margin(10.0))
            .show(ui, |ui| {
                top_bar(ui, setter, params, tuning, a4);
                ui.add_space(8.0);

                let fade = if live { 1.0 } else { 0.45 };
                let level_db = shared.level_db.load(Ordering::Relaxed);
                let cents = showing.map(|_| view.cents);
                panel(ui, 210.0, |ui| {
                    note_display(ui, view, showing, precise, fade, level_db);
                    ui.add_space(10.0);
                    needle(ui, cents, fade);
                    ui.add_space(8.0);
                    strobe(ui, view.strobe_offset, cents, live);
                });
                ui.add_space(8.0);
                let height = ui.available_height() - FOOTER_HEIGHT - 8.0;
                panel(ui, height, |ui| {
                    ui.label(RichText::new("STRINGS").size(13.0).color(LABEL));
                    ui.add_space(4.0);
                    strings_row(ui, tuning, showing);
                });
                ui.add_space(8.0);
                footer(ui, updates);
            });
    }
}

/// A rounded card, like the panels of the other Open plugins.
fn panel(ui: &mut egui::Ui, height: f32, add: impl FnOnce(&mut egui::Ui)) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    ui.painter().rect_filled(rect, 6.0, PANEL);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(Vec2::new(16.0, 12.0))));
    add(&mut child);
}

fn set<P: Param>(setter: &ParamSetter, param: &P, value: P::Plain) {
    setter.begin_set_parameter(param);
    setter.set_parameter(param, value);
    setter.end_set_parameter(param);
}

fn top_bar(ui: &mut egui::Ui, setter: &ParamSetter, params: &TunerParams, tuning: Tuning, a4: f32) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("OPEN GUITAR TUNER").size(17.0).strong().color(TEXT));
        ui.add_space(12.0);

        let mute = params.mute.value();
        if ui
            .selectable_label(mute, "Mute output")
            .on_hover_text("Silences the output, so you can tune quietly")
            .clicked()
        {
            set(setter, &params.mute, !mute);
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let mut reference = a4;
            let drag = ui.add(
                egui::DragValue::new(&mut reference)
                    .range(REFERENCE_RANGE)
                    .speed(0.2)
                    .fixed_decimals(0)
                    .suffix(" Hz"),
            );
            drag.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, format!("Reference A4, {a4:.0} Hz")));
            // Arrow keys step the reference while it has focus, and keep the focus there (ADR 0017).
            hold_arrow_keys(ui, &drag);
            if drag.has_focus() {
                let steps = arrow_steps(ui);
                if steps != 0.0 {
                    let next = (a4 + steps).clamp(*REFERENCE_RANGE.start(), *REFERENCE_RANGE.end()).round();
                    if next != a4 {
                        set(setter, &params.reference, next);
                    }
                }
            }
            if drag.drag_started() {
                setter.begin_set_parameter(&params.reference);
            }
            if drag.changed() {
                if !drag.dragged() {
                    setter.begin_set_parameter(&params.reference);
                }
                setter.set_parameter(&params.reference, reference.round());
                if !drag.dragged() {
                    setter.end_set_parameter(&params.reference);
                }
            }
            if drag.drag_stopped() {
                setter.end_set_parameter(&params.reference);
            }
            ui.label(RichText::new("A4").color(LABEL));
            ui.add_space(8.0);

            egui::ComboBox::from_id_salt("tuning")
                .selected_text(Tuning::variants()[tuning.to_index()])
                .width(150.0)
                .show_ui(ui, |ui| {
                    for (i, name) in Tuning::variants().iter().enumerate() {
                        let option = Tuning::from_index(i);
                        if ui.selectable_label(option == tuning, *name).clicked() {
                            set(setter, &params.tuning, option);
                        }
                    }
                });
        });
    });
}

fn note_display(ui: &mut egui::Ui, view: &View, showing: Option<i32>, precise: Option<f32>, fade: f32, level_db: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 90.0), Sense::hover());
    let painter = ui.painter_at(rect);
    let center = rect.center();

    painter.text(rect.left_top(), Align2::LEFT_TOP, "NOTE", FontId::proportional(13.0), LABEL);
    painter.text(rect.right_top(), Align2::RIGHT_TOP, "INPUT", FontId::proportional(13.0), LABEL);
    level_meter(
        &painter,
        Rect::from_min_size(rect.right_top() + Vec2::new(-80.0, 20.0), Vec2::new(80.0, 4.0)),
        level_db,
    );

    let Some(target) = showing else {
        painter.text(
            center + Vec2::new(0.0, 8.0),
            Align2::CENTER_CENTER,
            "Play a string",
            FontId::proportional(22.0),
            LABEL,
        );
        return;
    };

    // The readout and its colour come from the stretch fit once it has settled (ADR 0019).
    let shown = precise.unwrap_or(view.cents);
    let color = cents_color(shown).gamma_multiply(fade);
    let note_color = if shown.abs() <= IN_TUNE_CENTS {
        GREEN
    } else {
        Color32::WHITE
    }
    .gamma_multiply(fade);
    let letter = notes::note_letter(target);
    let galley = painter.layout_no_wrap(letter.to_owned(), FontId::proportional(72.0), note_color);
    let letter_pos = Pos2::new(center.x - galley.size().x / 2.0, rect.top() + 10.0);
    let letter_rect = Rect::from_min_size(letter_pos, galley.size());
    painter.galley(letter_pos, galley, note_color);
    painter.text(
        letter_rect.right_bottom() + Vec2::new(4.0, -14.0),
        Align2::LEFT_BOTTOM,
        notes::note_octave(target).to_string(),
        FontId::proportional(26.0),
        AMBER.gamma_multiply(fade),
    );

    let baseline = rect.center().y + 20.0;
    painter.text(
        Pos2::new(rect.left(), baseline),
        Align2::LEFT_BOTTOM,
        match precise {
            Some(cents) => format!("{cents:+.1}"),
            None => "--".to_owned(),
        },
        FontId::proportional(30.0),
        color,
    );
    painter.text(
        Pos2::new(rect.left(), baseline + 2.0),
        Align2::LEFT_TOP,
        "cents",
        FontId::proportional(14.0),
        LABEL,
    );
    painter.text(
        Pos2::new(rect.right(), baseline),
        Align2::RIGHT_BOTTOM,
        format!("{:.2}", view.freq),
        FontId::proportional(24.0),
        TEXT.gamma_multiply(fade),
    );
    painter.text(
        Pos2::new(rect.right(), baseline + 2.0),
        Align2::RIGHT_TOP,
        "Hz",
        FontId::proportional(14.0),
        LABEL,
    );
}

/// A scale from 50 cents flat to 50 cents sharp, with a needle.
fn needle(ui: &mut egui::Ui, cents: Option<f32>, fade: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 52.0), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, SEGMENT);

    let inner = rect.shrink2(Vec2::new(16.0, 8.0));
    let x_for = |c: f32| inner.left() + (c + 50.0) / 100.0 * inner.width();

    // The in-tune zone.
    painter.rect_filled(
        Rect::from_x_y_ranges(
            x_for(-IN_TUNE_CENTS)..=x_for(IN_TUNE_CENTS),
            inner.y_range(),
        ),
        2.0,
        GREEN.gamma_multiply(0.2),
    );

    for c in (-50..=50).step_by(5) {
        let x = x_for(c as f32);
        let major = c % 25 == 0;
        let len = if major { 16.0 } else { 8.0 };
        painter.line_segment(
            [
                Pos2::new(x, inner.bottom() - len),
                Pos2::new(x, inner.bottom()),
            ],
            Stroke::new(
                if c == 0 { 2.0_f32 } else { 1.0 },
                if major { LABEL } else { DIM },
            ),
        );
        if major {
            painter.text(
                Pos2::new(x, inner.top()),
                Align2::CENTER_TOP,
                if c == 0 {
                    "0".to_owned()
                } else {
                    format!("{c:+}")
                },
                FontId::proportional(11.0),
                IDLE,
            );
        }
    }

    if let Some(cents) = cents {
        let x = x_for(cents.clamp(-50.0, 50.0));
        let color = cents_color(cents).gamma_multiply(fade);
        painter.line_segment(
            [
                Pos2::new(x, rect.top() + 4.0),
                Pos2::new(x, rect.bottom() - 4.0),
            ],
            Stroke::new(3.0_f32, color),
        );
        painter.circle_filled(Pos2::new(x, rect.bottom() - 6.0), 4.0, color);
    }
}

/// Stripes that drift right when sharp and left when flat, and stand still in tune.
fn strobe(ui: &mut egui::Ui, offset: f32, cents: Option<f32>, live: bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, SEGMENT);

    let Some(cents) = cents else { return };
    let color = if !live {
        DIM
    } else if cents.abs() <= IN_TUNE_CENTS {
        GREEN
    } else {
        ACCENT
    };
    let period = 28.0;
    let width = period / 2.0;
    let shift = offset.rem_euclid(period);
    let mut x = rect.left() - period + shift;
    while x < rect.right() {
        let stripe = Rect::from_x_y_ranges(x..=x + width, rect.shrink(5.0).y_range());
        painter.rect_filled(stripe.intersect(rect.shrink(5.0)), 2.0, color);
        x += period;
    }
}

/// The open strings of the chosen tuning, with the one being tuned lit up.
fn strings_row(ui: &mut egui::Ui, tuning: Tuning, target: Option<i32>) {
    let strings = tuning.strings();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 36.0), Sense::hover());
    let painter = ui.painter_at(rect);
    if strings.is_empty() {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Chromatic: reads the nearest note",
            FontId::proportional(14.0),
            LABEL,
        );
        return;
    }

    let gap = 8.0;
    let count = strings.len() as f32;
    let width = ((rect.width() - gap * (count - 1.0)) / count).min(72.0);
    let total = width * count + gap * (count - 1.0);
    let mut x = rect.center().x - total / 2.0;
    for &string in strings {
        let cell = Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(width, rect.height()));
        let active = target == Some(string);
        painter.rect_filled(cell, 4.0, if active { ACCENT } else { SEGMENT });
        painter.text(
            cell.center(),
            Align2::CENTER_CENTER,
            notes::note_name(string),
            FontId::proportional(15.0),
            if active { Color32::WHITE } else { IDLE },
        );
        x += width + gap;
    }
}

/// The row under the strings: the update menu, at the right, out of the way of the readings.
fn footer(ui: &mut egui::Ui, updates: &mut Updates) {
    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), FOOTER_HEIGHT),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| update_menu(ui, updates),
    );
}

/// The update menu (ADR 0015): the notice when a newer release is out, and the opt-in setting.
/// The text says exactly what is sent. Nothing is downloaded or installed.
fn update_menu(ui: &mut egui::Ui, updates: &mut Updates) {
    let notice: Option<Notice> = updates.visible();
    // A new release lights the menu's text, so the notice doesn't look like the idle menu.
    let label = match &notice {
        Some(_) => RichText::new("New version").color(WARM).strong(),
        None => RichText::new("Updates").color(LABEL),
    };
    egui::ComboBox::from_id_salt("update-menu")
        .width(UPDATE_MENU_WIDTH)
        .selected_text(label)
        .show_ui(ui, |ui| {
            if let Some(n) = &notice {
                ui.label(format!("{} is out.", n.tag));
                if ui.button("Open release page").clicked() {
                    update_check::open_release_page(&n.url);
                }
                if ui.button("Skip this version").clicked() {
                    updates.skip(&n.tag);
                }
                if ui.button("Dismiss").clicked() {
                    updates.dismiss();
                }
                ui.separator();
            }
            let mut on = updates.state.enabled;
            if ui.checkbox(&mut on, "Check for updates").changed() {
                updates.set_enabled(on);
            }
            ui.label(RichText::new("Off by default. When on, at most once a day, it asks GitHub for the latest release. Sent: your IP address and this plugin's version. Nothing is downloaded or installed.").small());
        });
}

fn level_meter(painter: &egui::Painter, rect: Rect, level_db: f32) {
    painter.rect_filled(rect, 2.0, SEGMENT);
    let amount = ((level_db + 60.0) / 60.0).clamp(0.0, 1.0);
    let color = if level_db > -3.0 { RED } else { ACCENT };
    painter.rect_filled(
        Rect::from_min_size(rect.min, Vec2::new(rect.width() * amount, rect.height())),
        2.0,
        color,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accessibility::contrast;

    const PANELS: [Color32; 3] = [BACKGROUND, PANEL, SEGMENT];

    fn rgb(c: Color32) -> [u8; 3] {
        [c.r(), c.g(), c.b()]
    }

    #[test]
    fn text_meets_aa_on_every_panel() {
        // Labels and readouts are text: 4.5:1 on each panel they sit on.
        for text in [TEXT, IDLE, LABEL] {
            for panel in [BACKGROUND, PANEL] {
                assert!(contrast(rgb(text), rgb(panel)) >= 4.5, "{text:?} on {panel:?}");
            }
        }
        for panel in PANELS {
            assert!(contrast(rgb(IDLE), rgb(panel)) >= 4.5, "IDLE on {panel:?}");
        }
    }

    #[test]
    fn marks_meet_3_to_1_on_the_segment() {
        assert!(contrast(rgb(DIM), rgb(SEGMENT)) >= 3.0);
        assert!(contrast(rgb(ACCENT), rgb(PANEL)) >= 3.0);
    }

    #[test]
    fn the_colour_bands_are_ordered() {
        assert_eq!(cents_color(0.0), GREEN);
        assert_eq!(cents_color(IN_TUNE_CENTS), GREEN);
        assert_eq!(cents_color(CLOSE_CENTS), AMBER);
        assert_eq!(cents_color(CLOSE_CENTS + 0.1), RED);
        assert!(IN_TUNE_CENTS < CLOSE_CENTS);
    }
}
