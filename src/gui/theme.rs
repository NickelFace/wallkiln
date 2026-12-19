// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! theme.rs — the window's look, in the colours of the logo.

use eframe::egui::{self, Color32, RichText, Rounding, Stroke};

/// The logo's tile.
pub const NAVY: Color32 = Color32::from_rgb(0x2b, 0x2f, 0x45);
/// The inside of the logo's kiln.
pub const DEEP: Color32 = Color32::from_rgb(0x1c, 0x1e, 0x2c);
/// The kiln's arch.
pub const EMBER: Color32 = Color32::from_rgb(0xd9, 0x71, 0x3c);
/// The flame.
pub const FLAME: Color32 = Color32::from_rgb(0xff, 0xc2, 0x4b);

pub const TEXT: Color32 = Color32::from_rgb(0xe6, 0xe7, 0xee);
pub const MUTED: Color32 = Color32::from_rgb(0x9a, 0x9d, 0xb3);
pub const FAINT: Color32 = Color32::from_rgb(0x6b, 0x6f, 0x88);
pub const CARD: Color32 = Color32::from_rgb(0x24, 0x27, 0x3a);
pub const CARD_HOVER: Color32 = Color32::from_rgb(0x2e, 0x32, 0x4b);
pub const LINE: Color32 = Color32::from_rgb(0x3a, 0x3e, 0x58);
pub const ERROR: Color32 = Color32::from_rgb(0xe5, 0x6b, 0x5d);

/// The colour of text on the window itself, which is light when the system is.
pub fn text(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode {
        TEXT
    } else {
        Color32::from_gray(0x28)
    }
}

/// The same for text that matters less.
pub fn muted(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode {
        MUTED
    } else {
        Color32::from_gray(0x60)
    }
}

pub fn apply(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.override_text_color = Some(TEXT);
    v.panel_fill = DEEP;
    v.window_fill = Color32::from_rgb(0x22, 0x25, 0x37);
    v.extreme_bg_color = Color32::from_rgb(0x15, 0x17, 0x23);
    v.faint_bg_color = Color32::from_rgb(0x21, 0x24, 0x36);
    v.code_bg_color = NAVY;
    v.hyperlink_color = FLAME;
    v.warn_fg_color = FLAME;
    v.error_fg_color = ERROR;
    v.selection.bg_fill = Color32::from_rgb(0x8c, 0x48, 0x28);
    v.selection.stroke = Stroke::new(1.0_f32, FLAME);
    v.window_rounding = Rounding::same(10.0);
    v.menu_rounding = Rounding::same(8.0);
    v.window_stroke = Stroke::new(1.0_f32, LINE);

    let rounding = Rounding::same(6.0);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = DEEP;
    w.noninteractive.weak_bg_fill = DEEP;
    w.noninteractive.bg_stroke = Stroke::new(1.0_f32, LINE);
    w.noninteractive.fg_stroke = Stroke::new(1.0_f32, MUTED);
    w.inactive.bg_fill = NAVY;
    w.inactive.weak_bg_fill = NAVY;
    w.inactive.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(0x44, 0x49, 0x66));
    w.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    w.hovered.bg_fill = Color32::from_rgb(0x3a, 0x3f, 0x5e);
    w.hovered.weak_bg_fill = Color32::from_rgb(0x3a, 0x3f, 0x5e);
    w.hovered.bg_stroke = Stroke::new(1.0_f32, EMBER);
    w.hovered.fg_stroke = Stroke::new(1.5_f32, Color32::WHITE);
    w.active.bg_fill = EMBER;
    w.active.weak_bg_fill = EMBER;
    w.active.bg_stroke = Stroke::new(1.0_f32, FLAME);
    w.active.fg_stroke = Stroke::new(1.5_f32, Color32::WHITE);
    w.open.bg_fill = NAVY;
    w.open.weak_bg_fill = NAVY;
    w.open.bg_stroke = Stroke::new(1.0_f32, EMBER);
    for s in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        s.rounding = rounding;
    }
    ctx.set_visuals(v);

    ctx.style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(10.0, 4.0);
        s.spacing.interact_size.y = 24.0;
        s.spacing.menu_margin = egui::Margin::same(8.0);
        s.spacing.window_margin = egui::Margin::same(14.0);
    });
}

/// A button for the main action of its bar.
pub fn primary(text: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text.to_owned()).color(Color32::WHITE).strong()).fill(EMBER)
}

/// A small rounded label in `color`, for kinds and states.
pub fn pill(ui: &mut egui::Ui, text: &str, color: Color32) {
    egui::Frame::none()
        .fill(color.gamma_multiply(0.18))
        .rounding(Rounding::same(8.0))
        .inner_margin(egui::Margin::symmetric(6.0, 1.0))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(10.5).color(color));
        });
}

/// Messages that tell of a failure are shown in the error colour.
pub fn message_color(message: &str) -> Color32 {
    let m = message.to_lowercase();
    if ["fail", "could not", "cannot", "can't", "error", "not found", "no video was made"].iter().any(|w| m.contains(w)) {
        ERROR
    } else {
        MUTED
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn failures_are_told_apart() {
        assert_eq!(super::message_color("Failed to apply (exit status: 1)."), super::ERROR);
        assert_eq!(super::message_color("Wallpaper applied."), super::MUTED);
    }
}
