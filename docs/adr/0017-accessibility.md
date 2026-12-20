---
status: accepted
---

# Accessibility: arrow keys stay with the control, text reads by contrast, and controls carry labels

The editor is drawn with egui. Open Bass Pedalboard's ADR 0068 audited it, and most of its findings are about custom knobs and pedals. The tuner has few custom controls, so this ADR adopts the parts that apply.

## Decision

- **Arrow keys stay with the focused control.** The A4 reference is a drag value. When it has focus, the arrow keys step it by 1 Hz (Page Up and Page Down by 10 Hz), within 415 to 466 Hz, and egui doesn't move focus off it. egui otherwise moves focus to a neighbour on an arrow press, so `accessibility::hold_arrow_keys` sets a focus-lock filter for the arrow keys and pins focus. The same fix is wanted in Open Bass Pedalboard's custom controls, which don't set the filter yet.
- **Text meets 4.5:1 and marks meet 3:1.** The scale ticks and idle stripes (`DIM`) are lifted to grey 115,127,143 (about 3.5:1 on the segment). The idle string names and the scale numbers are a lighter `IDLE` grey (170,180,194), which passes 4.5:1 on every panel. `editor.rs`'s tests check these with the real constants.
- **Labels.** The reference control gives its name and value to egui (`WidgetInfo`), like the pedalboard's controls. Nothing reaches the operating system yet: egui's accessibility tree is off in nice-plug-egui, so the labels wait for a bridge (a later ADR, as in the pedalboard).
- **Colour.** The needle and readout use the cents colour and the note letter, and the text under them states the cents, so colour is not the only signal.

## Not done

- A screen reader bridge (AccessKit into the host's child window).
- Colour-vision changes: the tuner has no pedal colours to collide, and the three bands are told apart by the numbers beside them.
- A text-size setting, and checking the layout at a host zoom above 100 %. The window is fixed at 540 by 390 (`editor.rs`), so there is no smaller size to check.

## Consequences

- The arrow keys change the reference only while it has focus, so the rest of the window keeps the normal Tab order.
- The contrast tests fail if a palette change drops a label below 4.5:1 on its panel.
