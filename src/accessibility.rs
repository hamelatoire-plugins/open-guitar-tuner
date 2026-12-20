//! Keyboard control and the contrast arithmetic for the editor (ADR 0017).
//!
//! The editor draws its own controls, so the keyboard handling and the checks on the colours
//! live here, away from the painting. The palette itself stays in `editor.rs`; its tests sit
//! beside it so they read the real constants.

use egui::{Key, Ui};

/// The arrow and page keys pressed this frame, as signed steps: an arrow is one step, Page Up
/// and Page Down are ten. Right and Up raise the value, Left and Down lower it.
pub fn arrow_steps(ui: &Ui) -> f32 {
    ui.input(|i| {
        let mut steps = 0.0;
        if i.key_pressed(Key::ArrowUp) || i.key_pressed(Key::ArrowRight) {
            steps += 1.0;
        }
        if i.key_pressed(Key::ArrowDown) || i.key_pressed(Key::ArrowLeft) {
            steps -= 1.0;
        }
        if i.key_pressed(Key::PageUp) {
            steps += 10.0;
        }
        if i.key_pressed(Key::PageDown) {
            steps -= 10.0;
        }
        steps
    })
}

/// Keeps the arrow keys with a focused control. egui otherwise moves focus to a neighbour on an
/// arrow press, so the control would lose focus on the very key that changes it. Call while the
/// response has focus, before the control reads the keys. The filter is set first; the explicit
/// `move_focus(None)` on a press covers the frame where the filter isn't yet in place.
pub fn hold_arrow_keys(ui: &Ui, response: &egui::Response) {
    if !response.has_focus() {
        return;
    }
    let filter = egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() };
    ui.memory_mut(|m| m.set_focus_lock_filter(response.id, filter));
    if arrow_steps(ui) != 0.0 {
        ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
    }
}

#[cfg(test)]
/// WCAG 2.x relative luminance of an sRGB colour.
pub fn luminance(c: [u8; 3]) -> f64 {
    let lin = |v: u8| {
        let v = v as f64 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
}

#[cfg(test)]
/// WCAG contrast ratio between two colours, from 1 to 21.
pub fn contrast(a: [u8; 3], b: [u8; 3]) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

#[cfg(test)]
/// The smallest neutral grey whose contrast reaches `target` on every background, if any.
pub fn smallest_grey_for(target: f64, backgrounds: &[[u8; 3]]) -> Option<u8> {
    (0..=255u8).find(|&g| backgrounds.iter().all(|&bg| contrast([g, g, g], bg) >= target))
}

#[cfg(test)]
/// Machado, Oliveira and Fernandes (2009) colour-vision simulation at severity 1.0, in linear
/// RGB. `kind` is `"protan"`, `"deutan"` or `"tritan"`.
pub fn simulate(c: [u8; 3], kind: &str) -> [f64; 3] {
    let m: [[f64; 3]; 3] = match kind {
        "protan" => [[0.152286, 1.052583, -0.204868], [0.114503, 0.786281, 0.099216], [-0.003882, -0.048116, 1.051998]],
        "deutan" => [[0.367322, 0.860646, -0.227968], [0.280085, 0.672501, 0.047413], [-0.011820, 0.042940, 0.968881]],
        _ => [[1.255528, -0.076749, -0.178779], [-0.078411, 0.930809, 0.147602], [0.004733, 0.691367, 0.303900]],
    };
    let lin = linear(c);
    [0, 1, 2].map(|i| (m[i][0] * lin[0] + m[i][1] * lin[1] + m[i][2] * lin[2]).clamp(0.0, 1.0))
}

#[cfg(test)]
/// The linear-light values of an sRGB colour.
pub fn linear(c: [u8; 3]) -> [f64; 3] {
    let f = |v: u8| {
        let v = v as f64 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    [f(c[0]), f(c[1]), f(c[2])]
}

#[cfg(test)]
/// CIE L*a*b* of a linear-light colour.
pub fn lab(rgb_lin: [f64; 3]) -> [f64; 3] {
    let [r, g, b] = rgb_lin;
    let x = (0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.95047;
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let z = (0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.08883;
    let f = |t: f64| if t > 0.008856 { t.cbrt() } else { 7.787 * t + 16.0 / 116.0 };
    let (fx, fy, fz) = (f(x), f(y), f(z));
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

#[cfg(test)]
/// CIE76 colour difference between two linear-light colours.
pub fn delta_e(a: [f64; 3], b: [f64; 3]) -> f64 {
    let (la, lb) = (lab(a), lab(b));
    ((la[0] - lb[0]).powi(2) + (la[1] - lb[1]).powi(2) + (la[2] - lb[2]).powi(2)).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn black_on_white_is_21_to_1() {
        assert!((contrast([0, 0, 0], [255, 255, 255]) - 21.0).abs() < 0.01);
    }

    #[test]
    fn the_smallest_grey_that_passes_aa_on_a_dark_panel_is_found() {
        // Against black only, 4.5:1 needs a grey of about 118.
        let g = smallest_grey_for(4.5, &[[0, 0, 0]]).unwrap();
        assert!(contrast([g, g, g], [0, 0, 0]) >= 4.5);
        assert!(contrast([g - 1, g - 1, g - 1], [0, 0, 0]) < 4.5);
    }

    #[test]
    fn a_colour_identical_to_itself_has_no_difference_under_simulation() {
        let c = [230, 70, 60];
        assert!(delta_e(simulate(c, "deutan"), simulate(c, "deutan")) < 1e-9);
    }

    #[test]
    fn a_colour_pair_can_be_compared_for_colour_blindness() {
        // Two colours a deuteranope can't tell apart are close after simulation, and far apart normally.
        let (red, green) = ([230, 70, 60], [60, 180, 80]);
        let normal = delta_e(linear(red), linear(green));
        let deutan = delta_e(simulate(red, "deutan"), simulate(green, "deutan"));
        assert!(normal > 30.0, "normal {normal:.1}");
        assert!(deutan < normal, "deutan {deutan:.1}");
    }
}
